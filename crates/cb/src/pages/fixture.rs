//! The cardano-pq test fixture: a scratch repo standing in for the
//! post-quantum challenges repository, which has no data yet. One open
//! patch-mode challenge, `aiken-lms`, with a baseline, attempts from nine
//! people (failures included), six records up to a score of 3.4817, a lineage
//! six generations deep, landed patch files, its docs, a `context.toml` with
//! every display field (a cost of 643118 lovelace at the baseline, three budget
//! rows), and a `site.toml` with two upcoming challenges. One
//! submission, `mallory-xss`, is hostile: its text tries markup, a
//! `javascript:` URL, bidi overrides and a very long token.
//!
//! Every value here is asserted by later tests: change none of them without
//! changing those. Deterministic (no clock, no randomness) and cheap; each
//! call writes a fresh scratch directory, so parallel tests never share one.

use crate::patch::Header;
use crate::pipeline::RESULTS_SCHEMA;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(crate) const LONG_TOKEN_LEN: usize = 3000;

/// `head`, then `fill` up to `N` bytes, then `tail`.
const fn joined<const N: usize>(head: &str, fill: u8, tail: &str) -> [u8; N] {
    let (h, t) = (head.as_bytes(), tail.as_bytes());
    assert!(h.len() + t.len() <= N);
    let mut out = [fill; N];
    let mut i = 0;
    while i < h.len() {
        out[i] = h[i];
        i += 1;
    }
    let mut j = 0;
    while j < t.len() {
        out[N - t.len() + j] = t[j];
        j += 1;
    }
    out
}

const fn utf8(b: &[u8]) -> &str {
    match std::str::from_utf8(b) {
        Ok(s) => s,
        Err(_) => panic!("not UTF-8"),
    }
}

const SUMMARY_HEAD: &str =
    "<img src=x onerror=alert(1)> **bold** [x](javascript:alert(1)) \u{202E}evil\u{202C} ";
const SUMMARY_BYTES: [u8; SUMMARY_HEAD.len() + LONG_TOKEN_LEN] = joined(SUMMARY_HEAD, b'A', "");
/// mallory-xss's summary, in `results.jsonl` only: a patch header refuses the
/// bidi characters, so the entry stands for one written by other means.
pub(crate) const HOSTILE_SUMMARY: &str = utf8(&SUMMARY_BYTES);

const NOTES_HEAD: &str =
    "</pre><script>alert(1)</script>\n[click](javascript:alert(1))\nsee \u{202E}txt.exe\u{202C}\n";
const NOTES_BYTES: [u8; NOTES_HEAD.len() + LONG_TOKEN_LEN + 1] = joined(NOTES_HEAD, b'B', "\n");
/// The free-text notes of `mallory-xss.patch` (notes are not checked by `patch::split`).
pub(crate) const HOSTILE_NOTES: &str = utf8(&NOTES_BYTES);

pub(crate) const FIXTURE_SITE_TOML: &str = r##"[site]
title = "Cardano post-quantum challenges"
intro = "Make post-quantum signature checks cheap enough to use on Cardano mainnet today. Anyone can enter from a fork; every attempt is scored in public."
repo = "Ryun1/cardano-pq-challenges"
accent = "#5b3fd1"
accent_dark = "#b4a6ff"
setup = ["scripts/get-cb.sh", "export PATH=\"$PWD/bin:$PATH\""]

[[upcoming]]
slug = "plutus-slh-dsa"
title = "SLH-DSA-SHA2-128s verification in Plutus V3"
one_line = "Verify a stateless post-quantum signature on mainnet today, using only sha2_256."
when = "After aiken-lms"
link = "https://github.com/Ryun1/auto-research-challenge-builder/issues/121"

[[upcoming]]
slug = "zkposp-guest-cycles"
title = "Cheaper key-ownership proofs in OpenVM (CIP-0197)"
one_line = "Cut the zkVM execution cost of proving you own a Cardano key without revealing it."
when = "Later"
"##;

const SLUG: &str = "aiken-lms";

const CHALLENGE_TOML: &str = r#"[challenge]
slug = "aiken-lms"
family = "resource"
direction = "maximise"
status = "open"
runner = "ubuntu-24.04"
[submissions]
mode = "patch"
base = "baseline"
editable = ["program.flat.hex", "src/"]
max_patch_bytes = 262144
max_tree_bytes = 1048576
[commands]
setup = "./setup.sh"
verify = "./verifier/run"
score = "./bench/run"
[objective]
expr = "fee_ratio"
min_improvement_bips = 100
[inputs]
salted = true
"#;

const CONTEXT_TOML: &str = r#"one_line = "Verify LMS (RFC 8554) hash-based signatures in a Plutus V3 script as cheaply as possible."
stakes = "A hash-based signature check that fits one mainnet transaction lets Cardano scripts accept post-quantum keys today, without a hard fork."
cautions = ["The fee is for one signature check in isolation; a real validator adds its own costs around it."]

name = "LMS"
title = "LMS signatures in Plutus V3"
headline = "Make quantum-safe signatures affordable on Cardano."
params = "RFC 8554 · SHA-256 · H10 · W4"
plain = [
  "Every Cardano wallet today proves ownership with a signature (Ed25519) that a large enough quantum computer could forge.",
  "LMS is a different kind of signature, built only from hash functions, which quantum computers are not expected to break. Cardano smart contracts can already check one, but it's expensive: about 0.64 ₳ and nearly 40% of everything one transaction is allowed to compute.",
  "Your job: make that check cheaper, without ever accepting a bad signature. Every saving brings quantum-safe vaults and wallets on Cardano closer to practical.",
]
diagram = """
        public key (root)
        ┌────────┴────────┐
        ●                 ●
     ┌──┴──┐           ┌──┴──┐
     ●     ●    · · ·  ●     ●

   1,024 one-time keys (leaves)
   signature = 1 leaf + 10 hashes up"""
diagram_title = "lms-key.txt"
diagram_caption = "How an LMS key works: one public key, 1,024 one-time keys below it. Checking a signature means hashing your way up the tree."
rules = [
  "Change only the program (program.flat.hex) and its source.",
  "Never accept a bad signature. It's tested on 217 fresh cases, valid and broken.",
  "Beat the record by 1%, measured on 64 fresh signatures.",
  "One entry per pull request, up to 10 a day.",
  "Be honest about which AI model helped, or leave it out.",
]
judge_note = "It's a faithful re-implementation with extra safety checks. Every new record is also checked against the real node's evaluator. Where the two are known to differ, the judge is the stricter one."

[cost]
baseline = 643118
unit = "lovelace"
per = "signature check"

[[budget]]
key = "cpu_max"
label = "Compute"
limit = 10000000000

[[budget]]
key = "mem_max"
label = "Memory"
limit = 16500000

[[budget]]
key = "script_bytes"
label = "Program size"
limit = 16384

[scoring]
formula = "fee = memory × 0.0577 + compute × 0.0000721 + bytes × 15  (lovelace)"
explain = ["Size is paid every time the program runs, so a smaller program and a faster program both help. Trading one for the other is most of the game."]

[[checks]]
group = "Valid signatures"
cases = 16
catches = "random positions in the key"

[[checks]]
group = "Edge positions"
cases = 7
catches = "first and last keys; empty and long messages"

[[checks]]
group = "Tampered headers"
cases = 21
catches = "fields with extra bytes set"

[[checks]]
group = "Wrong types"
cases = 30
catches = "out-of-range values, mismatched settings"

[[checks]]
group = "Wrong sizes"
cases = 8
catches = "too short, too long, empty"

[[checks]]
group = "Flipped bits"
cases = 87
catches = "one bit changed anywhere"

[[checks]]
group = "Tampered keys"
cases = 48
catches = "one byte of the public key changed"

[[metrics]]
key = "fee_ratio"
label = "Fee ratio vs the reference"
unit = "×"
better = "higher"

[[metrics]]
key = "fee_mean_lovelace"
label = "Fee per signature (mean)"
unit = "lovelace"
better = "lower"

[[metrics]]
key = "script_bytes"
label = "Script size"
unit = "bytes"
better = "lower"

[[metrics]]
key = "cpu_mean"
label = "CPU per signature (mean)"
unit = "steps"
better = "lower"

[[metrics]]
key = "mem_mean"
label = "Memory per signature (mean)"
unit = "units"
better = "lower"

[[metrics]]
key = "cpu_max"
label = "CPU, worst signature"
unit = "steps"
better = "lower"

[[metrics]]
key = "mem_max"
label = "Memory, worst signature"
unit = "units"
better = "lower"

[[metrics]]
key = "fits_tx"
label = "Fits one transaction"

[[metrics]]
key = "fidelity_wrapper_fee"
label = "Fee inside the example validator"
unit = "lovelace"
better = "lower"
"#;

const README: &str = "# aiken-lms: LMS signature verification in Plutus V3

Make an on-chain check of an LMS (RFC 8554) hash-based signature as cheap as it can be. The script must accept every valid signature and refuse every forged one; the score is how much cheaper its fee is than the reference.
";

const PROMPT: &str = "Run `cb work aiken-lms` to get a working copy of the challenge.
Make the script in `work/aiken-lms/` cheaper while it still verifies every case.
When it is cheaper, write your patch with `cb patch`, check it with `cb score aiken-lms --patch` on the file it wrote, and open a pull request that adds only that file.
";

const SUBMITTING: &str = "# Submitting to aiken-lms

## 1. Fork and set up

Fork the repository and run `cb work aiken-lms` to get a working copy.

## 2. Make it cheaper

Edit `program.flat.hex` or `src/` until the script costs less and still verifies.

## 3. Write the patch

Run `cb patch` to turn your changes into one patch file under `submissions/`.

## 4. Open the PR

Open a pull request that adds only that file; CI scores it and comments.
";

const THREAT_MODEL: &str = "# Threat model

## What the verifier checks

- Every valid signature in the salted sample is accepted.
- Every forged or altered signature in the sample is refused.

## What it does not check

- Side channels: the script's cost may depend on the signature.
- Statefulness is the user's risk: a reused one-time key leaks.
";

/// (at, stage, status, submission, by, value, builds_on, pr)
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<f64>,
    Option<&'static str>,
    Option<u64>,
);

const MALLORY_BUILDS_ON: &str = "javascript:alert(1)//../../index";

/// results.jsonl, in order; entry `i` (from 1) is `ROWS[i - 1]`.
#[rustfmt::skip]
const ROWS: [Row; 22] = [
    ("2026-12-01T10:00:00Z", "baseline", "baseline", "baseline", "baseline", Some(1.0), None, None),
    ("2026-12-01T14:00:00Z", "pr", "valid_claim_better", "alice-prefix-once", "alice", Some(1.1254), Some("baseline"), Some(1)),
    ("2026-12-01T15:10:00Z", "promotion", "promoted", "alice-prefix-once", "alice", Some(1.1255), Some("baseline"), Some(1)),
    ("2026-12-01T18:00:00Z", "pr", "rejected", "bob-constant", "bob", None, Some("baseline"), Some(2)),
    ("2026-12-02T09:00:00Z", "pr", "valid_claim_better", "carol-bitwise-digits", "carol", Some(1.2010), Some("alice-prefix-once"), Some(3)),
    ("2026-12-02T10:30:00Z", "promotion", "promoted", "carol-bitwise-digits", "carol", Some(1.2003), Some("alice-prefix-once"), Some(3)),
    ("2026-12-02T12:00:00Z", "pr", "valid_not_promoted", "dave-tidy", "dave", Some(1.1300), Some("alice-prefix-once"), Some(4)),
    ("2026-12-02T13:00:00Z", "promotion", "valid_not_promoted", "dave-tidy", "dave", Some(1.1302), Some("alice-prefix-once"), Some(4)),
    ("2026-12-03T08:00:00Z", "pr", "valid_claim_better", "alice-unrolled", "alice", Some(1.3420), Some("carol-bitwise-digits"), Some(5)),
    ("2026-12-03T09:40:00Z", "promotion", "infra_failed", "alice-unrolled", "alice", None, Some("carol-bitwise-digits"), Some(5)),
    ("2026-12-03T11:00:00Z", "promotion", "promoted", "alice-unrolled", "alice", Some(1.3418), Some("carol-bitwise-digits"), Some(5)),
    ("2026-12-03T15:00:00Z", "pr", "valid_claim_better", "erin-kc-appends", "erin", Some(1.3601), Some("alice-unrolled"), Some(6)),
    ("2026-12-03T16:20:00Z", "promotion", "rejected", "erin-kc-appends", "erin", None, Some("alice-unrolled"), Some(6)),
    ("2026-12-04T09:00:00Z", "pr", "valid_not_promoted", "mallory-xss", "mallory", Some(1.2000), Some(MALLORY_BUILDS_ON), Some(7)),
    ("2026-12-04T10:00:00Z", "promotion", "valid_not_promoted", "mallory-xss", "mallory", Some(1.2001), Some(MALLORY_BUILDS_ON), Some(7)),
    ("2026-12-04T12:00:00Z", "pr", "valid_claim_better", "frank-w-batch", "frank", Some(1.3600), Some("alice-unrolled"), Some(8)),
    ("2026-12-04T13:00:00Z", "pr", "rejected", "bob-constant", "bob", None, Some("baseline"), Some(2)),
    ("2026-12-04T14:00:00Z", "promotion", "promoted", "frank-w-batch", "frank", Some(1.3597), Some("alice-unrolled"), Some(8)),
    ("2026-12-04T16:00:00Z", "pr", "valid_claim_better", "grace-merkle-path", "grace", Some(2.1104), Some("frank-w-batch"), Some(9)),
    ("2026-12-04T17:10:00Z", "promotion", "promoted", "grace-merkle-path", "grace", Some(2.1100), Some("frank-w-batch"), Some(9)),
    ("2026-12-04T19:00:00Z", "pr", "valid_claim_better", "heidi-flat-chains", "heidi", Some(3.4834), Some("grace-merkle-path"), Some(10)),
    ("2026-12-04T20:30:00Z", "promotion", "promoted", "heidi-flat-chains", "heidi", Some(3.4817), Some("grace-merkle-path"), Some(10)),
];

/// (id, builds_on, model, harness, summary)
type HeaderRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
);

/// The header of each landed patch: (id, builds_on, model, harness, summary). Every results
/// entry of that submission carries the same model, harness and summary, as `pipeline::record`
/// copies them from the header; no `Model` gives `model: ""`, no `Harness` no `harness` key.
/// The one deliberate difference: mallory-xss's results entries carry `HOSTILE_SUMMARY` and a
/// bidi `harness`, which a header refuses (they stand for entries written by other means).
const HEADERS: [HeaderRow; 8] = [
    (
        "alice-prefix-once",
        "baseline",
        Some("claude-fable-5-2"),
        Some("claude-code"),
        "build the I‖q prefix once",
    ),
    (
        "carol-bitwise-digits",
        "alice-prefix-once",
        Some("gpt-6"),
        Some("codex"),
        "read Winternitz digits with bitwise ops",
    ),
    (
        "dave-tidy",
        "alice-prefix-once",
        None,
        None,
        "tidy the helper names",
    ),
    (
        "alice-unrolled",
        "carol-bitwise-digits",
        Some("claude-fable-5-2"),
        Some("claude-code"),
        "unroll the Winternitz chains",
    ),
    (
        "mallory-xss",
        "baseline",
        Some("<b>m</b>"),
        Some("claude-code"),
        "<img src=x onerror=alert(1)>",
    ),
    (
        "frank-w-batch",
        "alice-unrolled",
        Some("claude-fable-5-2"),
        Some("claude-code"),
        "batch the W hash calls",
    ),
    (
        "grace-merkle-path",
        "frank-w-batch",
        Some("gpt-6"),
        Some("codex"),
        "walk the Merkle path without copying",
    ),
    (
        "heidi-flat-chains",
        "grace-merkle-path",
        Some("claude-fable-5-2"),
        Some("claude-code"),
        "flatten the chains into one loop",
    ),
];

fn header(id: &str) -> Option<Header> {
    HEADERS
        .iter()
        .find(|h| h.0 == id)
        .map(|&(_, builds_on, model, harness, summary)| Header {
            challenge: SLUG.into(),
            builds_on: builds_on.into(),
            summary: summary.into(),
            model: model.map(String::from),
            harness: harness.map(String::from),
        })
}

/// (key, baseline value) of the cost metrics, which a submission's runs scale by `1/value`.
const COSTS: [(&str, f64); 6] = [
    ("fee_mean_lovelace", 643118.0),
    ("cpu_mean", 3383000000.0),
    ("mem_mean", 6436000.0),
    ("cpu_max", 3879000000.0),
    ("mem_max", 6993000.0),
    ("fidelity_wrapper_fee", 702000.0),
];
const BASELINE_SCRIPT_BYTES: i64 = 1852;
const HOST: &str = "github-actions Linux; x86_64; 4 cpus";

/// Depth from `baseline` along `builds_on`; an unknown parent counts as depth 0.
fn generation(id: &str) -> i64 {
    if id == "baseline" {
        return 0;
    }
    match ROWS.iter().find(|r| r.3 == id).and_then(|r| r.6) {
        Some(parent) if parent != id && ROWS.iter().any(|r| r.3 == parent) => {
            generation(parent) + 1
        }
        _ => 1,
    }
}

/// A run's metrics: the cost metrics scaled by `1/value`, the script size by generation.
fn metrics(id: &str, value: f64) -> Value {
    let mut m = json!({
        "fee_ratio": value,
        "script_bytes": BASELINE_SCRIPT_BYTES - 60 * generation(id),
        "fits_tx": true,
        "guard": "pass",
    });
    for (k, base) in COSTS {
        m[k] = json!((base / value).round() as i64);
    }
    m
}

/// Entry `i` (from 1) of results.jsonl.
fn entry(i: usize, row: &Row) -> Value {
    let &(at, stage, status, id, by, value, builds_on, pr) = row;
    // A run that failed still records what the patch measured at its claim.
    let claim = ROWS
        .iter()
        .find(|r| r.3 == id && r.1 == "pr" && r.5.is_some())
        .and_then(|r| r.5);
    let run_status = match status {
        "infra_failed" | "rejected" => status,
        _ => "valid",
    };
    // A promotion's runs are paired: candidate/record on one sample, here the value over the
    // record standing before the entry (4 decimals), so the ratio agrees with the decision.
    let record_then = ROWS[..i - 1]
        .iter()
        .rev()
        .find(|r| r.2 == "baseline" || (r.1 == "promotion" && r.2 == "promoted"))
        .and_then(|r| r.5);
    let ratio = match (value, record_then) {
        (Some(v), Some(rec)) => (v / rec * 10_000.0).round() / 10_000.0,
        _ => 1.0,
    };
    let n_runs = match (stage, value) {
        ("pr", Some(_)) => 1,
        ("pr", None) => 0,
        _ => 2,
    };
    let runs: Vec<Value> = (0..n_runs)
        .map(|r| {
            let seed = ((i * 2 + r + 1) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            json!({
                "seed": seed.to_string(),
                "value": value,
                "status": run_status,
                "sandboxed": true,
                "paired": if stage == "promotion" { json!({"ratio": ratio}) } else { Value::Null },
                "host": HOST,
                "metrics": metrics(id, value.or(claim).unwrap_or(1.0)),
            })
        })
        .collect();
    let mut e = json!({
        "schema": RESULTS_SCHEMA, "slug": SLUG, "at": at, "stage": stage, "status": status,
        "reason": "", "submission": id, "by": by, "commit": format!("{i:040x}"),
        "model": "claude-fable-5-2", "harness": "claude-code", "expr": "fee_ratio",
        "value": value, "runs": runs,
    });
    if let Some(b) = builds_on {
        e["builds_on"] = b.into();
    }
    if let Some(p) = pr {
        e["pr"] = p.into();
    }
    if let Some(h) = header(id) {
        e["model"] = h.model.unwrap_or_default().into();
        match h.harness {
            Some(x) => e["harness"] = x.into(),
            None => drop(e.as_object_mut().unwrap().remove("harness")),
        }
        e["summary"] = h.summary.into();
    }
    // Entries from 2 December on carry the step they were decided with, as `pipeline::record`
    // now writes it; the first day's are older and have none.
    if i > 3 {
        e["min_improvement_bips"] = 100.into();
    }
    match i {
        3 => e["record_before"] = 1.0.into(),
        4 => {
            e["reason"] =
                "verify failed: case 2 (salted valid) returned 0 at /home/runner/x".into();
            e["summary"] = "always return 0".into();
        }
        10 => e["reason"] = "infra: runner lost".into(),
        13 => e["reason"] = "verify failed: case 4 (partial compare)".into(),
        14 | 15 => {
            e["summary"] = HOSTILE_SUMMARY.into();
            e["model"] = "<b>m</b>".into();
            e["harness"] = "claude\u{202E}edoc".into();
            if i == 14 {
                e["reason"] = "<script>alert(1)</script>: x".into();
            }
        }
        17 => e["reason"] = "gate: header names another challenge".into(),
        _ => {}
    }
    e
}

/// 80 lower-case hex characters, fixed by `tag` and `n`.
fn hex_line(tag: &str, n: u64) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ n;
    (0..5)
        .map(|k| {
            for b in tag.bytes().chain([k as u8]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
            format!("{h:016x}")
        })
        .collect()
}

/// One hunk replacing the baseline's first two hex lines, plus `extra` added lines.
fn hex_diff(id: &str, extra: &[&str]) -> String {
    let mut d = format!(
        "diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1,2 +1,{} @@\n-{}\n-{}\n+{}\n+{}\n",
        2 + extra.len(),
        hex_line("baseline", 1),
        hex_line("baseline", 2),
        hex_line(id, 1),
        hex_line(id, 2),
    );
    for l in extra {
        d += &format!("+{l}\n");
    }
    d
}

/// A landed patch file: its `HEADERS` header, blank line, notes, diff.
fn patch_text(id: &str, notes: &str, diff: &str) -> String {
    format!("{}{notes}\n{diff}", header(id).unwrap().render())
}

fn landed_patches() -> Vec<(&'static str, String)> {
    let notes = |a: &str| {
        format!("{a}\nMeasured with cb score on the salted sample before opening the PR.\n")
    };
    // With a context line, so the fixture's patches hold each kind of diff line without the
    // builder's git history.
    let lms = "diff --git a/src/lms.ak b/src/lms.ak\n--- a/src/lms.ak\n+++ b/src/lms.ak\n@@ -40,1 +40,4 @@\n }\n+fn chain_15(x: ByteArray) -> ByteArray {\n+  x |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step |> step\n+}\n";
    let simple =
        |id: &'static str, first: &str| (id, patch_text(id, &notes(first), &hex_diff(id, &[])));
    vec![
        simple(
            "alice-prefix-once",
            "The I‖q prefix is the same for every hash in a chain, so it is built once.",
        ),
        simple(
            "carol-bitwise-digits",
            "Digits come from shifts and masks instead of division.",
        ),
        simple("dave-tidy", "Renames only; the cost should not move."),
        (
            "alice-unrolled",
            patch_text(
                "alice-unrolled",
                &notes("Each chain is unrolled to its fixed length of 15 steps."),
                &(hex_diff("alice-unrolled", &[]) + lms),
            ),
        ),
        (
            "mallory-xss",
            patch_text(
                "mallory-xss",
                HOSTILE_NOTES,
                &hex_diff("mallory-xss", &["// \u{202E}hidden\u{202C}"]),
            ),
        ),
        simple(
            "frank-w-batch",
            "Hashes of one chain step are batched into one call.",
        ),
        simple(
            "grace-merkle-path",
            "The authentication path is read in place instead of copied.",
        ),
        simple(
            "heidi-flat-chains",
            "All Winternitz chains run in one flat loop.",
        ),
    ]
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The fixture site under `theme = "aero"`, with accents that pass on its backgrounds.
pub(crate) fn fixture_site_toml_aero() -> String {
    FIXTURE_SITE_TOML
        .replace("[site]\n", "[site]\ntheme = \"aero\"\n")
        .replace("#5b3fd1", "#1d5fd6")
        .replace("#b4a6ff", "#7fb0ff")
}

/// `pq_repo` under the Aero theme.
pub(crate) fn aero_repo() -> PathBuf {
    let dir = pq_repo();
    write(&dir.join(super::config::FILE), &fixture_site_toml_aero());
    dir
}

/// A scratch repo: site.toml, challenges/aiken-lms (open, patch mode, results, landed patches, docs). No git.
pub(crate) fn pq_repo() -> PathBuf {
    let dir = crate::paths::scratch("pq-repo");
    write(&dir.join(super::config::FILE), FIXTURE_SITE_TOML);
    let ch = dir.join("challenges").join(SLUG);
    for (name, text) in [
        ("challenge.toml", CHALLENGE_TOML),
        (crate::context::FILE, CONTEXT_TOML),
        ("README.md", README),
        ("PROMPT.md", PROMPT),
        ("SUBMITTING.md", SUBMITTING),
        ("THREAT_MODEL.md", THREAT_MODEL),
        ("RULES.md", "# Rules\n\nIds, limits and conduct.\n"),
    ] {
        write(&ch.join(name), text);
    }
    let results: String = ROWS
        .iter()
        .enumerate()
        .map(|(i, row)| entry(i + 1, row).to_string() + "\n")
        .collect();
    write(&ch.join("results.jsonl"), &results);
    for (id, text) in landed_patches() {
        write(&ch.join(format!("submissions/{id}.patch")), &text);
    }
    dir
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{current_record, read_results};

    fn results() -> Vec<Value> {
        read_results(&pq_repo().join("challenges"), SLUG).unwrap()
    }

    #[test]
    fn fixture_repo_is_well_formed() {
        let repo = pq_repo();
        let root = repo.join("challenges");
        let spec = crate::challenge::Spec::load(&root.join("aiken-lms")).unwrap();
        assert!(spec.patch_mode().is_some());
        let results = crate::pipeline::read_results(&root, "aiken-lms").unwrap();
        assert_eq!(results.len(), 22);
        assert_eq!(
            crate::pipeline::current_record(&results).unwrap()["submission"],
            "heidi-flat-chains"
        );
        let ctx = crate::context::Context::load(&root.join("aiken-lms"))
            .unwrap()
            .unwrap();
        assert_eq!(ctx.metrics.len(), 9);
        // Every display field is set and passes its rule.
        assert!(ctx.warnings.is_empty(), "{:?}", ctx.warnings);
        assert_eq!(ctx.cost.as_ref().unwrap().baseline, 643118.0);
        assert_eq!(ctx.budget.len(), 3);
        assert!(ctx.diagram.contains('●') && ctx.diagram.contains('·'));
        assert!(ctx.rules.len() == 5 && ctx.plain.len() == 3);
        assert_eq!(super::super::config::load(&repo).upcoming.len(), 2);
        let subs = root.join("aiken-lms/submissions");
        let mut landed: Vec<String> = std::fs::read_dir(&subs)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        landed.sort();
        assert_eq!(
            landed,
            [
                "alice-prefix-once.patch",
                "alice-unrolled.patch",
                "carol-bitwise-digits.patch",
                "dave-tidy.patch",
                "frank-w-batch.patch",
                "grace-merkle-path.patch",
                "heidi-flat-chains.patch",
                "mallory-xss.patch"
            ]
        );
        for f in &landed {
            let text = std::fs::read_to_string(subs.join(f)).unwrap();
            assert!(crate::patch::split(&text).is_ok(), "{f}");
        }
        let out = crate::paths::scratch("fixture-site");
        crate::feed::build(
            &root,
            &out,
            "https://ryun1.github.io/cardano-pq-challenges",
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        assert!(out.join("feeds/aiken-lms.json").exists());
    }

    #[test]
    fn the_site_toml_parses_with_two_upcoming() {
        let c = super::super::config::parse(FIXTURE_SITE_TOML).unwrap();
        assert_eq!(c.title, "Cardano post-quantum challenges");
        assert_eq!(c.repo.as_deref(), Some("Ryun1/cardano-pq-challenges"));
        let slugs: Vec<&str> = c.upcoming.iter().map(|u| u.slug.as_str()).collect();
        assert_eq!(slugs, ["plutus-slh-dsa", "zkposp-guest-cycles"]);
        assert_eq!(c.upcoming[0].when, "After aiken-lms");
        assert_eq!(c.upcoming[1].link, None);
    }

    #[test]
    fn the_record_attempts_and_people() {
        let r = results();
        let rec = current_record(&r).unwrap();
        assert_eq!(
            (rec["submission"].as_str(), rec["by"].as_str()),
            (Some("heidi-flat-chains"), Some("heidi"))
        );
        assert_eq!(rec["value"], 3.4817);
        assert_eq!(rec["runs"][0]["metrics"]["script_bytes"], 1492);
        assert_eq!(rec["runs"][0]["paired"]["ratio"], 1.6501); // 3.4817 / 2.1100
        assert_eq!(rec["runs"][0]["metrics"]["fee_mean_lovelace"], 184714);
        // Six records, each beating the one before by the 1% step.
        let records: Vec<f64> = r
            .iter()
            .filter(|e| e["status"] == "promoted")
            .map(|e| e["value"].as_f64().unwrap())
            .collect();
        assert_eq!(records, [1.1255, 1.2003, 1.3418, 1.3597, 2.11, 3.4817]);
        assert!(records.windows(2).all(|w| w[1] >= w[0] * 1.01));
        let base = &r[0];
        assert_eq!(
            (base["status"].as_str(), base["value"].as_f64()),
            (Some("baseline"), Some(1.0))
        );
        assert_eq!(
            base["runs"][0]["metrics"],
            json!({"fee_ratio": 1.0, "fee_mean_lovelace": 643118, "script_bytes": 1852,
                   "cpu_mean": 3383000000_i64, "mem_mean": 6436000, "cpu_max": 3879000000_i64,
                   "mem_max": 6993000, "fits_tx": true, "fidelity_wrapper_fee": 702000, "guard": "pass"})
        );
        assert_eq!(r.iter().filter(|e| e["stage"] == "pr").count(), 11);
        let mut people: Vec<&str> = r
            .iter()
            .filter(|e| e["stage"] != "baseline")
            .filter_map(|e| e["by"].as_str())
            .collect();
        people.sort();
        people.dedup();
        assert_eq!(
            people,
            ["alice", "bob", "carol", "dave", "erin", "frank", "grace", "heidi", "mallory"]
        );
        let commits: std::collections::HashSet<&str> =
            r.iter().filter_map(|e| e["commit"].as_str()).collect();
        assert_eq!(commits.len(), 22);
        assert_eq!(r[21]["commit"], format!("{:040x}", 22));
        // Runs: two per decision entry, one per scored pr entry, none for a pr without a value.
        for e in &r {
            let n = e["runs"].as_array().unwrap().len();
            let want = match (e["stage"].as_str(), e["value"].is_null()) {
                (Some("pr"), true) => 0,
                (Some("pr"), false) => 1,
                _ => 2,
            };
            assert_eq!(n, want, "{e}");
        }
        assert_eq!(
            r.iter()
                .filter(|e| e.get("record_before").is_some())
                .count(),
            1
        );
        // The first day's entries predate the stored step; the rest carry the spec's 100.
        let steps: Vec<Option<u64>> = r
            .iter()
            .map(|e| e["min_improvement_bips"].as_u64())
            .collect();
        assert_eq!(steps[..3], [None, None, None]);
        assert!(steps[3..].iter().all(|s| *s == Some(100)));
    }

    #[test]
    fn the_lineage_chain() {
        let r = results();
        let parent = |id: &str| {
            r.iter()
                .find(|e| e["submission"] == id)
                .and_then(|e| e["builds_on"].as_str())
                .map(String::from)
        };
        let mut chain = vec!["heidi-flat-chains".to_string()];
        while let Some(p) = parent(chain.last().unwrap()) {
            chain.push(p);
        }
        assert_eq!(
            chain,
            [
                "heidi-flat-chains",
                "grace-merkle-path",
                "frank-w-batch",
                "alice-unrolled",
                "carol-bitwise-digits",
                "alice-prefix-once",
                "baseline"
            ]
        );
        assert_eq!(generation("alice-unrolled"), 3);
        assert_eq!(generation("frank-w-batch"), 4);
        assert_eq!(generation("heidi-flat-chains"), 6);
        assert_eq!(generation("mallory-xss"), 1);
        let mallory = r.iter().find(|e| e["submission"] == "mallory-xss").unwrap();
        assert_eq!(mallory["runs"][0]["metrics"]["script_bytes"], 1792);
    }

    #[test]
    fn landed_patches_match_the_results() {
        let ch = pq_repo().join("challenges").join(SLUG);
        let r = read_results(ch.parent().unwrap(), SLUG).unwrap();
        let mut ids: Vec<&str> = r
            .iter()
            .filter(|e| e["stage"] != "baseline")
            .filter_map(|e| e["submission"].as_str())
            .collect();
        ids.dedup();
        for id in ids {
            let landed = ch.join(format!("submissions/{id}.patch")).exists();
            assert_eq!(
                landed,
                !matches!(id, "bob-constant" | "erin-kc-appends"),
                "{id}"
            );
        }
        let unrolled =
            std::fs::read_to_string(ch.join("submissions/alice-unrolled.patch")).unwrap();
        let (h, notes, diff) = crate::patch::split(&unrolled).unwrap();
        assert_eq!(
            (h.builds_on.as_str(), h.summary.as_str()),
            ("carol-bitwise-digits", "unroll the Winternitz chains")
        );
        assert_eq!(notes.lines().filter(|l| !l.is_empty()).count(), 2);
        assert_eq!(diff.matches("diff --git ").count(), 2);
        assert!(diff.contains("diff --git a/src/lms.ak b/src/lms.ak"));
        assert_eq!(
            diff.lines()
                .filter(|l| l.starts_with("+") && !l.starts_with("+++"))
                .count(),
            5
        );
        let hex = hex_line("alice-unrolled", 1);
        assert!(hex.len() == 80 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(
            diff.contains(&format!("\n+{hex}\n"))
                && diff.contains(&format!("\n-{}\n", hex_line("baseline", 1)))
        );
    }

    #[test]
    fn the_hostile_submission_carries_every_attack() {
        assert_eq!(HOSTILE_SUMMARY.len(), SUMMARY_HEAD.len() + LONG_TOKEN_LEN);
        assert!(HOSTILE_SUMMARY.ends_with(&"A".repeat(LONG_TOKEN_LEN)));
        for attack in [
            "<img src=x onerror=alert(1)>",
            "**bold**",
            "javascript:alert(1)",
            "\u{202E}evil\u{202C}",
        ] {
            assert!(HOSTILE_SUMMARY.contains(attack), "{attack}");
        }
        for attack in [
            "</pre><script>alert(1)</script>",
            "[click](javascript:alert(1))",
            "\u{202E}txt.exe\u{202C}",
        ] {
            assert!(HOSTILE_NOTES.contains(attack), "{attack}");
        }
        assert!(HOSTILE_NOTES.ends_with(&format!("\n{}\n", "B".repeat(LONG_TOKEN_LEN))));

        let ch = pq_repo().join("challenges").join(SLUG);
        let r = read_results(ch.parent().unwrap(), SLUG).unwrap();
        for e in [&r[13], &r[14]] {
            assert_eq!(e["submission"], "mallory-xss");
            assert_eq!(e["summary"], HOSTILE_SUMMARY);
            assert_eq!(e["model"], "<b>m</b>");
            assert_eq!(e["harness"], "claude\u{202E}edoc");
            assert_eq!(e["builds_on"], "javascript:alert(1)//../../index");
        }
        assert_eq!(r[13]["reason"], "<script>alert(1)</script>: x");

        let text = std::fs::read_to_string(ch.join("submissions/mallory-xss.patch")).unwrap();
        let (h, notes, diff) = crate::patch::split(&text).unwrap();
        assert_eq!(
            (h.summary.as_str(), h.builds_on.as_str()),
            ("<img src=x onerror=alert(1)>", "baseline")
        );
        assert_eq!(notes, format!("{HOSTILE_NOTES}\n"));
        assert!(diff.contains("\n+// \u{202E}hidden\u{202C}\n"));
        // The header refuses what results.jsonl carries: why the summary lives there only.
        let refused = text.replacen(
            "Summary: <img src=x onerror=alert(1)>",
            &format!("Summary: {}", &HOSTILE_SUMMARY[..90]),
            1,
        );
        assert!(crate::patch::split(&refused).is_err());
    }

    /// Each landed patch's header model, harness and summary are on every results entry of
    /// its submission, as `pipeline::record` copies them; mallory-xss's summary and harness
    /// are the one deliberate exception (a header refuses the hostile text).
    #[test]
    fn results_entries_agree_with_their_patch_header() {
        let ch = pq_repo().join("challenges").join(SLUG);
        let r = read_results(ch.parent().unwrap(), SLUG).unwrap();
        let mut checked = 0;
        for f in std::fs::read_dir(ch.join("submissions")).unwrap().flatten() {
            let name = f.file_name().into_string().unwrap();
            let id = name.strip_suffix(".patch").unwrap();
            let text = std::fs::read_to_string(f.path()).unwrap();
            let (h, _, _) = crate::patch::split(&text).unwrap();
            let entries: Vec<&Value> = r.iter().filter(|e| e["submission"] == id).collect();
            assert!(!entries.is_empty(), "{id}");
            for e in entries {
                assert_eq!(
                    e["model"],
                    h.model.clone().unwrap_or_default(),
                    "{id} model"
                );
                let builds_on = if id == "mallory-xss" {
                    MALLORY_BUILDS_ON
                } else {
                    h.builds_on.as_str()
                };
                assert_eq!(e["builds_on"], builds_on, "{id} builds_on");
                if id == "mallory-xss" {
                    assert_eq!(e["summary"], HOSTILE_SUMMARY);
                    assert_eq!(e["harness"], "claude\u{202E}edoc");
                    continue;
                }
                assert_eq!(e["summary"], h.summary.as_str(), "{id} summary");
                assert_eq!(
                    e.get("harness").and_then(Value::as_str),
                    h.harness.as_deref(),
                    "{id} harness"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 15);
        let carol = r
            .iter()
            .find(|e| e["submission"] == "carol-bitwise-digits" && e["stage"] == "promotion")
            .unwrap();
        assert_eq!(
            (carol["model"].as_str(), carol["harness"].as_str()),
            (Some("gpt-6"), Some("codex"))
        );
        for dave in r.iter().filter(|e| e["submission"] == "dave-tidy") {
            assert_eq!(dave["model"], "");
            assert!(dave.get("harness").is_none());
        }
        let base = &r[0];
        assert_eq!(
            (base["model"].as_str(), base["harness"].as_str()),
            (Some("claude-fable-5-2"), Some("claude-code"))
        );
        assert!(base.get("summary").is_none());
        assert_eq!(r[3]["summary"], "always return 0");
        assert!(r
            .iter()
            .filter(|e| e["submission"] == "erin-kc-appends")
            .all(|e| e.get("summary").is_none()));
    }

    #[test]
    fn the_prompt_checks_with_cb_score() {
        let p = std::fs::read_to_string(pq_repo().join("challenges").join(SLUG).join("PROMPT.md"))
            .unwrap();
        assert_eq!(p.lines().count(), 3);
        // `cb work` makes the copy; `cb score` checks the patch (a second `cb work` would not).
        assert_eq!(p.matches("cb work aiken-lms").count(), 1, "{p}");
        assert!(
            p.contains("cb score aiken-lms --patch") && !p.contains("again"),
            "{p}"
        );
        assert!(p.contains("cheaper") && !p.contains("faster"));
    }

    #[test]
    fn the_fixture_is_deterministic() {
        let (a, b) = (pq_repo(), pq_repo());
        assert_ne!(a, b);
        for f in [
            "results.jsonl",
            "submissions/alice-unrolled.patch",
            "submissions/mallory-xss.patch",
        ] {
            let p = |d: &Path| std::fs::read(d.join("challenges").join(SLUG).join(f)).unwrap();
            assert_eq!(p(&a), p(&b), "{f}");
        }
    }

    /// Builds the site over the fixture into `$CB_SITE_OUT` (default `<workspace>/target/site-fixture`).
    #[test]
    #[ignore]
    fn write_fixture_site() {
        let out = std::env::var_os("CB_SITE_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/site-fixture")
            });
        let root = pq_repo().join("challenges");
        crate::feed::build(
            &root,
            &out,
            "https://ryun1.github.io/cardano-pq-challenges",
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        println!("fixture site: {}", out.join("index.html").display());
    }

    /// `write_fixture_site` under `theme = "aero"`, into `$CB_SITE_OUT` (default
    /// `<workspace>/target/site-aero`).
    #[test]
    #[ignore]
    fn write_aero_fixture_site() {
        let out = std::env::var_os("CB_SITE_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/site-aero")
            });
        let root = aero_repo().join("challenges");
        crate::feed::build(
            &root,
            &out,
            "https://ryun1.github.io/cardano-pq-challenges",
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        println!("aero fixture site: {}", out.join("index.html").display());
    }
}
