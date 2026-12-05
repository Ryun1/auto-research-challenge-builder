# Status site rebuild: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `cb feed` writes a static, multi-page, participant-ready status site: a hub, a page per challenge and a page per submission, plus agent briefs. It serves `Ryun1/cardano-pq-challenges` (patch mode) and the builder's in-place and research challenges from the same binary.

**Architecture:** `pages.rs` keeps assembling the per-challenge JSON (additions only), and new submodules under `crates/cb/src/pages/` render every page as HTML in Rust through one escaping module (`html.rs`), the only path from a string to markup. Small scripts (`lib.js`, `enhance.js`) add copy buttons, filters, relative times and the theme toggle. Today's research map moves to `research.js`, loaded only on research pages. A repo-root `site.toml` gives each site its identity and upcoming challenges, and `context.toml` gains optional `[[metrics]]` labels.

**Tech Stack:** Rust (crate `cb`; dependencies stay `libc`, `clap`, `serde`, `serde_json`, `toml`), plain CSS and ES5-style JavaScript embedded with `include_str!`, `node --test` (Node's built-in runner, no packages) for the pure JS functions.

**Spec:** `docs/superpowers/specs/2026-12-05-site-rebuild-design.md`. Background: `docs/superpowers/specs/2026-12-04-cardano-pq-challenges-design.md` §3, §4, §7, and `docs/pipeline.md` "Patch submissions".

## Global Constraints

- Fully static output that works on GitHub Pages under a sub-path; no build step other than `cb feed`.
- No network requests to third parties (no CDNs, web fonts, analytics or trackers); everything is embedded in the `cb` binary, so weigh every byte.
- Works without JavaScript for the essential content where practical, and degrades readably where not.
- Accessible: keyboard, contrast, reduced motion, colour not the only signal.
- Every value that originates in a submission (login, id, summary, model, harness, notes, diff text, error text) is untrusted and is only ever inserted as text, never as HTML, and never into a URL except through a strict allowlist.
- The machine-readable feeds (`feeds/<slug>.json`, `challenges.json`) stay stable for existing consumers, with additions only.
- `cb` gains no new crate dependencies (it has libc, clap, serde, serde_json, toml).
- Work in this plan's own worktree and branch, cut from `main`. Commit per task; do not push or open a PR without the maintainer saying so.
- Do not edit `crates/cb/src/challenge.rs`, `preflight.rs`, `kits/`, `docs/pipeline.md`, `README.md` or `crates/cb/Cargo.toml` (the kit plan owns them). The only shared-file edit is `crates/cb/src/context.rs` in Task 1.
- No new `mod` lines in `main.rs`: new Rust files are submodules of `pages` (`crates/cb/src/pages/<name>.rs`, declared with `mod <name>;` inside `pages.rs`).
- Every internal link names its file (`aiken-lms/index.html`, `../index.html`) and is relative. Only `404.html` and `agent.md` use absolute URLs, built from `--base-url`.
- Generated output is deterministic for a given repo and `--at`: no clock reads in Rust rendering (relative times are JS-only).
- `cargo test`, `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` pass after every task. Run one test with `cargo test -p cb <name>`.
- After every task the site still generates: `cargo run -q -p cb -- feed --root challenges --out /tmp/site-check --base-url http://localhost --at 2026-12-05T00:00:00Z` exits 0. In tasks before Task 13 the pages may look unstyled; their content must be right.

## Review Focus

The five failure modes most likely to bite. Each is pinned to a test in the task named.

1. A submission-written string (summary, notes, diff line, model, harness, builds_on, reason) reaches markup or an `href` on a new surface: the hostile fixture submission renders as inert text on every page, and no attribute anywhere holds `javascript:`. Pinned in Task 5 (`html_escapes_and_links_only_through_the_allowlist`) and Task 11 (`the_hostile_submission_is_inert_on_every_page`).
2. The site breaks for an in-place or a research challenge: the builder's real `challenges/` directory still generates a page for `ledger-cbor` and `coin-select`, with their numbers. Pinned in Task 6 (`the_builders_challenges_still_generate`).
3. A page needs a field the JSON does not carry, or an old entry lacks it (no `runs`, no `metrics`, a promoted patch whose file was removed): the page shows a dash or leaves the row out, and never panics. Pinned in Task 10 (`a_submission_page_survives_missing_fields`).
4. Deployment under a sub-path (`https://ryun1.github.io/cardano-pq-challenges/`) with a link that starts at `/`, or names a directory or a file that was never written. Pinned in Task 6 (`every_link_resolves_under_a_sub_path`).
5. An empty challenge (open, no baseline) or a site with no challenges renders "NaN", "undefined", "null" or an empty chart. Pinned in Task 8 (`a_pending_challenge_says_what_happens_next`) and Task 7 (`a_hub_with_nothing_open`).

## File map

| File | Responsibility |
|---|---|
| `crates/cb/src/context.rs` | `[[metrics]]` labels (Task 1 only) |
| `crates/cb/src/pages.rs` | the challenge JSON (existing), `write()` orchestration, `mod` declarations |
| `crates/cb/src/pages/config.rs` | `site.toml`: `SiteConfig`, `Upcoming`, accent contrast |
| `crates/cb/src/pages/fixture.rs` | `#[cfg(test)]` the pq-repo fixture and `write_fixture_site` |
| `crates/cb/src/pages/data.rs` | the new JSON: public runs, patches and lineage, verdicts, activity, threat model, upcoming |
| `crates/cb/src/pages/brief.rs` | `agent.md` texts |
| `crates/cb/src/pages/html.rs` | `Html`, escaping, `Href` allowlist, element helpers |
| `crates/cb/src/pages/layout.rs` | the page shell, breadcrumbs, relative prefixes, `404.html`; `#[cfg(test)]` link checker |
| `crates/cb/src/pages/num.rs` | number and time formatting shared by pages |
| `crates/cb/src/pages/hub.rs` | `index.html` |
| `crates/cb/src/pages/challenge.rs` | `<slug>/index.html` |
| `crates/cb/src/pages/chart.rs` | the step chart and the ruler, as SVG |
| `crates/cb/src/pages/lineage.rs` | the lineage tree |
| `crates/cb/src/pages/submission.rs` | `<slug>/s/<key>.html` |
| `crates/cb/src/pages/diff.rs` | notes and diff rendering |
| `crates/cb/assets/site/style.css` | the whole visual system (rewritten) |
| `crates/cb/assets/site/lib.js` | pure functions, browser global `CB` and CommonJS export |
| `crates/cb/assets/site/enhance.js` | DOM enhancements on every page |
| `crates/cb/assets/site/research.js` | the research map, tree and panel, moved from `app.js` |
| `crates/cb/assets/site/test/lib.test.js` | `node --test` tests of `lib.js` |
| `crates/cb/assets/site/app.js` | deleted in Task 10 |
| `crates/cb/src/feed.rs` | passes `base_url` to `pages::write` (Task 4) |
| `site.toml` | the builder's own site identity (Task 1) |
| `.github/workflows/ci.yml` | `CB_REQUIRE_NODE: '1'` on the `cargo test` step (Task 12) |
| `docs/site.md` | how the site is built, `site.toml`, `[[metrics]]`, the untrusted-text rules (Task 15) |

## Coordination with the kit plan

The kit plan (UPLC kit, `aiken-lms` in the new repo) runs in parallel and owns `challenge.rs`, `preflight.rs`, `kits/`, `docs/pipeline.md`, `README.md` and the version in `crates/cb/Cargo.toml`. The lines of contact are:

1. **`crates/cb/src/context.rs`, Task 1 only.** A new field `#[serde(default)] pub metrics: Vec<MetricLabel>` is appended after `value_levers` in `struct Context`, and the new struct `MetricLabel` is added after `struct Lever`. Its checks go in `Context::parse`, just before the `if p.is_empty()` at the end. `preflight.rs:690` calls `Context::load` unchanged, so a bad `[[metrics]]` fails preflight with no edit there. Because `Context` is `deny_unknown_fields`, **a `context.toml` with `[[metrics]]` fails to load on any `cb` built before this merges**. The kit plan must not put `[[metrics]]` in `kits/uplc/` templates or in `aiken-lms/context.toml` until a released `cb` contains Task 1. The site renders without labels (a collapsed list of raw metric keys) until then. The labels recommended for `aiken-lms` are those in Task 2's fixture.
2. **Accessors read from `Spec`:** `patch_mode()`, `editable()`, `max_tree_bytes()`, `challenge.{status, direction, family, runner}`, `objective.{expr, min_improvement_bips}`, `inputs.salted`, `targets`. If the kit plan renames any of these, the merge must update `pages.rs` and `pages/data.rs`. Nothing here adds a key to `challenge.toml`.
3. **`pipeline::read_results`, `pipeline::current_record`, `patch::{split, is_id, strip_invisible, is_invisible}`** are used read-only, with their current signatures.
4. **`crates/cb/src/main.rs` is untouched.** `pages::write` gains a `base_url` parameter, and its only caller is `feed::build` (this plan).
5. **`.github/workflows/ci.yml`:** one `env` line (Task 12). If the kit plan edits the same step, keep both.
6. **Docs:** this plan writes `docs/site.md` and does not edit `README.md`. After both merge, the kit plan (or a follow-up) may link `docs/site.md` from the README.
7. **The new repo's Site workflow** (kit plan) needs a `site.toml` at that repo's root. Its exact content is Task 2's `FIXTURE_SITE_TOML` with the real intro.

---

### Task 1: `site.toml` and `[[metrics]]` (the one shared-file task)

**Files:**
- Create: `crates/cb/src/pages/config.rs`, `site.toml` (repo root)
- Modify: `crates/cb/src/context.rs` (struct `Context`, new `MetricLabel`, `Context::parse` checks, tests), `crates/cb/src/pages.rs` (`mod config;`)

**Interfaces:**
- Produces (`pages/config.rs`):
  ```rust
  pub(crate) const PAPER_LIGHT: &str = "#F5F6F8";
  pub(crate) const PAPER_DARK: &str = "#161A21";
  pub(crate) const DEFAULT_ACCENT: (&str, &str) = ("#0F6B7A", "#5CC3D1");
  #[derive(Clone, Debug, Serialize)]
  pub(crate) struct SiteConfig { pub title: String, pub intro: String, pub repo: Option<String>,
      pub public_repo: bool, pub accent: String, pub accent_dark: String,
      pub setup: Vec<String>, pub upcoming: Vec<Upcoming> }
  #[derive(Clone, Debug, Serialize)]
  pub(crate) struct Upcoming { pub slug: String, pub title: String, pub one_line: String,
      pub when: String, pub link: Option<String> }
  impl Default for SiteConfig   // title "Auto-research challenges", intro "", repo None, public_repo true, DEFAULT_ACCENT, no setup, no upcoming
  /// Strict parse: every problem, or the config.
  pub(crate) fn parse(src: &str) -> Result<SiteConfig, Vec<String>>;
  /// `<repo_root>/site.toml`: missing → default; broken → each problem on stderr prefixed "site.toml: ", then default.
  pub(crate) fn load(repo_root: &Path) -> SiteConfig;
  /// WCAG 2 contrast ratio of two #rrggbb colours (≥ 1.0); None if either is not #rrggbb.
  pub(crate) fn contrast(a: &str, b: &str) -> Option<f64>;
  /// The repo root for a challenges root: its parent, or "." when that is empty.
  pub(crate) fn repo_root(root: &Path) -> PathBuf;
  ```
- Produces (`context.rs`): `pub struct MetricLabel { pub key: String, pub label: String, #[serde(default)] pub unit: String, #[serde(default)] pub better: String, #[serde(default)] pub note: String }`, which derives the same traits as `Lever`, and `Context.metrics: Vec<MetricLabel>`.
- `site.toml` rules: a `[site]` table with `deny_unknown_fields`. `title` 1–80 chars; `intro` ≤ 600; `repo` matches `^[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}$`; `accent`/`accent_dark` `#rrggbb` (any case, stored lower-case) with `contrast(accent, PAPER_LIGHT) >= 4.5` and `contrast(accent_dark, PAPER_DARK) >= 4.5`. An accent that fails its check is a problem in `parse`; `load` then falls back to the whole default. `setup` ≤ 4 items, each 1–120 chars with no control character. `[[upcoming]]` ≤ 8 items: `slug` matching `patch::is_id`, `title` 1–120, `one_line` 1–200, `when` ≤ 80 (default ""), `link` starting `https://github.com/`, ≤ 200 chars, with no whitespace, `"`, `<`, `>` or `\`.
- `[[metrics]]` rules: ≤ 12 items; `key` matches `^[a-z][a-z0-9_]{0,39}$` and is unique; `label` 1–200; `unit` ≤ 40; `better` is `""`, `"higher"` or `"lower"`; `note` ≤ 1500. Messages follow the existing style, e.g. `metrics[0].key: [a-z][a-z0-9_]{0,39}`.

- [ ] **Step 1: Write the failing tests.**

```rust
// pages/config.rs
#[test]
fn site_toml_parses_and_defaults() {
    let c = parse("[site]\ntitle = \"PQ\"\nrepo = \"Ryun1/cardano-pq-challenges\"\naccent = \"#5B3FD1\"\naccent_dark = \"#b4a6ff\"\nsetup = [\"scripts/get-cb.sh\"]\n\n[[upcoming]]\nslug = \"plutus-slh-dsa\"\ntitle = \"SLH-DSA\"\none_line = \"x\"\n").unwrap();
    assert_eq!(c.title, "PQ");
    assert_eq!(c.accent, "#5b3fd1");
    assert!(c.public_repo);
    assert_eq!(c.upcoming[0].slug, "plutus-slh-dsa");
    assert_eq!(c.upcoming[0].link, None);
    let d = SiteConfig::default();
    assert_eq!((d.title.as_str(), d.repo.clone()), ("Auto-research challenges", None));
    let dir = crate::paths::scratch("site-toml-none");
    assert_eq!(load(&dir).title, "Auto-research challenges");
}

#[test]
fn site_toml_refusals() {
    for (src, needle) in [
        ("[site]\ntitle = \"\"\n", "title"),
        ("[site]\ntitle = \"t\"\nrepo = \"a/b/c\"\n", "repo"),
        ("[site]\ntitle = \"t\"\naccent = \"#ffff00\"\n", "accent"),          // 1.01:1 on the paper
        ("[site]\ntitle = \"t\"\naccent = \"red\"\n", "accent"),
        ("[site]\ntitle = \"t\"\nsetup = [\"a\\nb\"]\n", "setup"),
        ("[site]\ntitle = \"t\"\nlogo = \"x\"\n", "logo"),
        ("[site]\ntitle = \"t\"\n[[upcoming]]\nslug = \"x\"\ntitle = \"t\"\none_line = \"o\"\n", "slug"),
        ("[site]\ntitle = \"t\"\n[[upcoming]]\nslug = \"abc\"\ntitle = \"t\"\none_line = \"o\"\nlink = \"javascript:alert(1)\"\n", "link"),
    ] {
        let e = parse(src).unwrap_err().join("; ");
        assert!(e.contains(needle), "{src}: {e}");
    }
    let dir = crate::paths::scratch("site-toml-broken");
    std::fs::write(dir.join("site.toml"), "[site]\ntitle = 3\n").unwrap();
    assert_eq!(load(&dir).title, "Auto-research challenges");   // warns, never fails
}

#[test]
fn contrast_matches_wcag() {
    assert_eq!(contrast("#000000", "#ffffff").map(|r| (r * 100.0).round()), Some(2100.0));
    assert!(contrast(DEFAULT_ACCENT.0, PAPER_LIGHT).unwrap() >= 4.5);
    assert!(contrast(DEFAULT_ACCENT.1, PAPER_DARK).unwrap() >= 4.5);
    assert!(contrast("#5b3fd1", PAPER_LIGHT).unwrap() >= 4.5 && contrast("#b4a6ff", PAPER_DARK).unwrap() >= 4.5);
    assert_eq!(contrast("#fff", "#000000"), None);
}

// context.rs
#[test]
fn metric_labels_parse_and_are_checked() {
    let base = "one_line = \"o\"\nstakes = \"s\"\n";
    let ok = format!("{base}[[metrics]]\nkey = \"script_bytes\"\nlabel = \"Script size\"\nunit = \"bytes\"\nbetter = \"lower\"\n");
    let c = Context::parse(&ok).unwrap().unwrap();
    assert_eq!(c.metrics[0].key, "script_bytes");
    assert_eq!(c.metrics[0].better, "lower");
    for (bad, needle) in [("key = \"Script\"\nlabel = \"l\"", "metrics[0].key"),
                          ("key = \"a\"\nlabel = \"l\"\nbetter = \"up\"", "metrics[0].better"),
                          ("key = \"a\"\nlabel = \"\"", "metrics[0].label")] {
        let e = Context::parse(&format!("{base}[[metrics]]\n{bad}\n")).unwrap_err();
        assert!(e.contains(needle), "{e}");
    }
    let dup = format!("{base}[[metrics]]\nkey = \"a\"\nlabel = \"l\"\n[[metrics]]\nkey = \"a\"\nlabel = \"m\"\n");
    assert!(Context::parse(&dup).unwrap_err().contains("metrics[1].key"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb site_toml contrast_matches metric_labels`. Expected: compile errors (the functions don't exist).
- [ ] **Step 3: Implement** `pages/config.rs` and the `context.rs` additions. `parse` deserialises into private `#[serde(deny_unknown_fields)]` raw structs (with `Option` for defaults), then validates. A TOML error is one problem that names the key from the toml error text. Contrast uses sRGB relative luminance: channel `c/255`, `≤ 0.03928 ? c/12.92 : ((c+0.055)/1.055)^2.4`, `L = 0.2126R + 0.7152G + 0.0722B`, ratio `(L1+0.05)/(L2+0.05)` with `L1 ≥ L2`.
- [ ] **Step 4: Write `site.toml`** at the builder's repo root:
  ```toml
  [site]
  title = "Auto-research challenges"
  intro = "Open optimisation challenges for Cardano infrastructure, judged by CI. Every attempt is recorded; a record stands only when two runs on main agree."
  repo = "Ryun1/auto-research-challenge-builder"
  public_repo = false
  ```
- [ ] **Step 5: Run** `cargo test`. Expected: all pass, including every existing `context.rs` test.
- [ ] **Step 6: Commit** `site: site.toml config and context.toml [[metrics]] labels`.

---

### Task 2: The cardano-pq fixture repo

The real repository has no data yet. Every later task is checked against this fixture.

**Files:**
- Create: `crates/cb/src/pages/fixture.rs` (`#[cfg(test)] mod fixture;` in `pages.rs`)

**Interfaces:**
- Consumes: `config::parse`, `context::Context::load`, `patch::split`, `Spec::load`, `pipeline::read_results`.
- Produces:
  ```rust
  /// A scratch repo: site.toml, challenges/aiken-lms (open, patch mode, results, landed patches, docs). No git.
  pub(crate) fn pq_repo() -> PathBuf;
  pub(crate) const FIXTURE_SITE_TOML: &str;
  pub(crate) const HOSTILE_SUMMARY: &str;   // in results.jsonl only
  pub(crate) const HOSTILE_NOTES: &str;     // in mallory-xss.patch
  pub(crate) const LONG_TOKEN_LEN: usize = 3000;
  #[test] #[ignore] fn write_fixture_site()  // builds the site into $CB_SITE_OUT or <workspace>/target/site-fixture, prints the path
  ```

**The fixture, exactly.** `challenges/aiken-lms/challenge.toml` is shaped like `patchgate::tests::repo_with_status`, with these values: slug `aiken-lms`, family `resource`, direction `maximise`, status `open`, runner `ubuntu-24.04`. `[submissions]`: mode `patch`, base `baseline`, editable `["program.flat.hex", "src/"]`, `max_patch_bytes = 262144`, `max_tree_bytes = 1048576`. `[objective]`: expr `fee_ratio`, `min_improvement_bips = 100`. `[inputs] salted = true`. Plus `README.md` (`# aiken-lms: LMS signature verification in Plutus V3` and one prose paragraph), `PROMPT.md` (three lines that use `cb work aiken-lms`), `SUBMITTING.md` (`## 1. Fork and set up`, `## 2. Make it cheaper`, `## 3. Write the patch`, `## 4. Open the PR`, each with one prose line), and `THREAT_MODEL.md` (two `## ` sections with two bullets each; one bullet reads `Statefulness is the user's risk: a reused one-time key leaks.`). `context.toml` has `one_line = "Verify LMS (RFC 8554) hash-based signatures in a Plutus V3 script as cheaply as possible."`, a `stakes` sentence, one caution, and these `[[metrics]]` (key, label, unit, better):

| key | label | unit | better |
|---|---|---|---|
| `fee_ratio` | Fee ratio vs the reference | × | higher |
| `fee_mean_lovelace` | Fee per signature (mean) | lovelace | lower |
| `script_bytes` | Script size | bytes | lower |
| `cpu_mean` | CPU per signature (mean) | steps | lower |
| `mem_mean` | Memory per signature (mean) | units | lower |
| `cpu_max` | CPU, worst signature | steps | lower |
| `mem_max` | Memory, worst signature | units | lower |
| `fits_tx` | Fits one transaction | | |
| `fidelity_wrapper_fee` | Fee inside the example validator | lovelace | lower |

`results.jsonl` (schema `crate::pipeline::RESULTS_SCHEMA`, slug `aiken-lms`), in this order. Every entry has `commit` set to a distinct 40-hex string (`format!("{:040x}", i)`). `model` is `claude-fable-5-2` and `harness` `claude-code` unless shown, and `reason` is `""` unless shown. Each promotion and baseline entry has two `runs`. Each `pr` entry with a value has one run. Every run has `seed` (a decimal string), `value`, `status`, `sandboxed: true`, `paired` (`{"ratio": 1.0}` at promotion, else null), `host: "github-actions Linux; x86_64; 4 cpus"`, and `metrics` carrying all nine keys above plus `"guard": "pass"`. Baseline metrics: `fee_ratio` 1.0, `fee_mean_lovelace` 615000, `script_bytes` 1852, `cpu_mean` 3383000000, `mem_mean` 6436000, `cpu_max` 3879000000, `mem_max` 6993000, `fits_tx` true, `fidelity_wrapper_fee` 702000. A submission's run metrics scale the cost metrics by `1/value` (rounded to integers), with `script_bytes` = 1852 − 60 × generation (Task 3 states the rule).

| # | at | stage | status | submission | by | value | builds_on | pr | notes |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 2026-12-01T10:00:00Z | baseline | baseline | baseline | baseline | 1.0 | | | |
| 2 | 2026-12-01T14:00:00Z | pr | valid_claim_better | alice-prefix-once | alice | 1.1254 | baseline | 1 | summary `build the I‖q prefix once` |
| 3 | 2026-12-01T15:10:00Z | promotion | promoted | alice-prefix-once | alice | 1.1255 | baseline | 1 | `record_before` 1.0 |
| 4 | 2026-12-01T18:00:00Z | pr | rejected | bob-constant | bob | null | baseline | 2 | reason `verify failed: case 2 (salted valid) returned 0 at /home/runner/x`; summary `always return 0` |
| 5 | 2026-12-02T09:00:00Z | pr | valid_claim_better | carol-bitwise-digits | carol | 1.2010 | alice-prefix-once | 3 | model `gpt-6`, harness `codex` |
| 6 | 2026-12-02T10:30:00Z | promotion | promoted | carol-bitwise-digits | carol | 1.2003 | alice-prefix-once | 3 | |
| 7 | 2026-12-02T12:00:00Z | pr | valid_not_promoted | dave-tidy | dave | 1.1300 | alice-prefix-once | 4 | model `""`, no harness key |
| 8 | 2026-12-02T13:00:00Z | promotion | valid_not_promoted | dave-tidy | dave | 1.1302 | alice-prefix-once | 4 | |
| 9 | 2026-12-03T08:00:00Z | pr | valid_claim_better | alice-unrolled | alice | 1.3420 | carol-bitwise-digits | 5 | summary `unroll the Winternitz chains` |
| 10 | 2026-12-03T09:40:00Z | promotion | infra_failed | alice-unrolled | alice | null | carol-bitwise-digits | 5 | reason `infra: runner lost` |
| 11 | 2026-12-03T11:00:00Z | promotion | promoted | alice-unrolled | alice | 1.3418 | carol-bitwise-digits | 5 | |
| 12 | 2026-12-03T15:00:00Z | pr | valid_claim_better | erin-kc-appends | erin | 1.3601 | alice-unrolled | 6 | |
| 13 | 2026-12-03T16:20:00Z | promotion | rejected | erin-kc-appends | erin | null | alice-unrolled | 6 | reason `verify failed: case 4 (partial compare)` |
| 14 | 2026-12-04T09:00:00Z | pr | valid_not_promoted | mallory-xss | mallory | 1.2000 | **hostile** | 7 | the hostile entry, below |
| 15 | 2026-12-04T10:00:00Z | promotion | valid_not_promoted | mallory-xss | mallory | 1.2001 | **hostile** | 7 | |
| 16 | 2026-12-04T12:00:00Z | pr | valid_claim_better | frank-w-batch | frank | 1.3600 | alice-unrolled | 8 | no promotion yet: waiting |
| 17 | 2026-12-04T13:00:00Z | pr | rejected | bob-constant | bob | null | baseline | 2 | reason `gate: header names another challenge` |

The hostile entries (14, 15) have:
- `summary` = `HOSTILE_SUMMARY` = `"<img src=x onerror=alert(1)> **bold** [x](javascript:alert(1)) \u{202E}evil\u{202C} "` followed by `"A".repeat(LONG_TOKEN_LEN)`;
- `model` = `"<b>m</b>"`, `harness` = `"claude\u{202E}edoc"`, `builds_on` = `"javascript:alert(1)//../../index"`;
- `reason` = `"<script>alert(1)</script>: x"` on entry 14.

Landed patch files in `submissions/` (all except `bob-constant`, which never landed, and `erin-kc-appends`, removed on rejection): `alice-prefix-once`, `carol-bitwise-digits`, `dave-tidy`, `alice-unrolled`, `mallory-xss`, `frank-w-batch`. Each has a valid header (`Challenge: aiken-lms`, `Builds-on`, `Model`, `Harness`, `Summary`, all without invisible characters), a blank line, two lines of notes, then `diff --git a/program.flat.hex b/program.flat.hex` with one hunk changing two 80-column hex lines, and for `alice-unrolled` a second file `src/lms.ak` adding three lines. `mallory-xss.patch` has header `Summary: <img src=x onerror=alert(1)>` and `Builds-on: baseline`, and its notes are `HOSTILE_NOTES` = `"</pre><script>alert(1)</script>\n[click](javascript:alert(1))\nsee \u{202E}txt.exe\u{202C}\n"` + `"B".repeat(LONG_TOKEN_LEN)` + `"\n"`. Its diff adds a line `+// \u{202E}hidden\u{202C}`.

`site.toml` = `FIXTURE_SITE_TOML`:
```toml
[site]
title = "Cardano post-quantum challenges"
intro = "Make post-quantum signature checks cheap enough to use on Cardano mainnet today. Anyone can enter from a fork; every attempt is scored in public."
repo = "Ryun1/cardano-pq-challenges"
accent = "#5b3fd1"
accent_dark = "#b4a6ff"
setup = ["scripts/get-cb.sh"]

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
```

- [ ] **Step 1: Write the test** (it fails until the fixture exists):

```rust
#[test]
fn fixture_repo_is_well_formed() {
    let repo = pq_repo();
    let root = repo.join("challenges");
    let spec = crate::challenge::Spec::load(&root.join("aiken-lms")).unwrap();
    assert!(spec.patch_mode().is_some());
    let results = crate::pipeline::read_results(&root, "aiken-lms").unwrap();
    assert_eq!(results.len(), 17);
    assert_eq!(crate::pipeline::current_record(&results).unwrap()["submission"], "alice-unrolled");
    let ctx = crate::context::Context::load(&root.join("aiken-lms")).unwrap().unwrap();
    assert_eq!(ctx.metrics.len(), 9);
    assert_eq!(super::config::load(&repo).upcoming.len(), 2);
    let subs = root.join("aiken-lms/submissions");
    let mut landed: Vec<String> = std::fs::read_dir(&subs).unwrap().flatten()
        .map(|e| e.file_name().into_string().unwrap()).collect();
    landed.sort();
    assert_eq!(landed, ["alice-prefix-once.patch", "alice-unrolled.patch", "carol-bitwise-digits.patch",
                        "dave-tidy.patch", "frank-w-batch.patch", "mallory-xss.patch"]);
    for f in &landed {
        let text = std::fs::read_to_string(subs.join(f)).unwrap();
        assert!(crate::patch::split(&text).is_ok(), "{f}");
    }
    let out = crate::paths::scratch("fixture-site");
    crate::feed::build(&root, &out, "https://ryun1.github.io/cardano-pq-challenges", "2026-12-05T00:00:00Z").unwrap();
    assert!(out.join("feeds/aiken-lms.json").exists());
}
```

- [ ] **Step 2: Run** `cargo test -p cb fixture_repo_is_well_formed`. Expected: fails (no `pq_repo`).
- [ ] **Step 3: Implement** `fixture.rs`. Build entries with a small local helper `entry(i, at, stage, status, id, by, value, builds_on, pr) -> Value` and write them as JSON lines. Build the patch text with a helper `patch_text(id, builds_on, summary, notes, diff) -> String`.
- [ ] **Step 4: Run** `cargo test -p cb fixture_repo_is_well_formed`, then `cargo test -p cb write_fixture_site -- --ignored --nocapture`. Expected: PASS, and a printed path whose `index.html` opens.
- [ ] **Step 5: Commit** `site: cardano-pq fixture repo for the site`.

---

### Task 3: Data: public runs, patches, verdicts and lineage

**Files:**
- Create: `crates/cb/src/pages/data.rs` (`mod data;` in `pages.rs`)
- Modify: `crates/cb/src/pages.rs` (`challenge()`: each attempt gains `runs`, `page`; patch mode gains `patches`)

**Interfaces:**
- Produces (`pages/data.rs`):
  ```rust
  /// The public part of an entry's runs. Per run: seed (only if 1–24 ASCII digits, else null), value, status,
  /// sandboxed (bool or null), paired_ratio (paired.ratio as a finite number, or null), host (clipped to 120),
  /// metrics (public_metrics). Never verify_detail or host_policy.
  pub(crate) fn public_runs(entry: &Value) -> Value;
  /// At most 40 keys matching ^[a-z][a-z0-9_]{0,39}$, whose values are finite numbers, booleans, or strings matching ^[a-z0-9_.-]{1,24}$.
  pub(crate) fn public_metrics(m: &Value) -> serde_json::Map<String, Value>;
  /// One of: "record", "former_record", "valid", "rejected", "deciding", "failed_checks", "run_failed".
  pub(crate) fn verdict(entries: &[&Value], landed: bool, current_record_id: Option<&str>) -> &'static str;
  /// Patch mode: one object per submission id, in order of first appearance.
  pub(crate) fn patches(slug: &str, attempts_newest_first: &[Value], landed: &dyn Fn(&str) -> bool, current_record_id: Option<&str>) -> Vec<Value>;
  /// The page of an attempt: "<slug>/s/<id>.html" (patch mode, id passes patch::is_id) or "<slug>/s/<commit>.html" (in-place, 40 lower-hex); else None.
  pub(crate) fn attempt_page(slug: &str, patch_mode: bool, attempt: &Value) -> Option<String>;
  ```
- The `verdict` rules, applied to one id's entries in order: any `promotion`/`promoted` gives `record` if the id is `current_record_id`, else `former_record`. Otherwise any `promotion`/`valid_not_promoted` gives `valid`, and any `promotion`/`rejected` gives `rejected`. Otherwise, `landed` gives `deciding`. Otherwise the newest entry decides: `rejected` gives `failed_checks`, `infra_failed` gives `run_failed`, anything else `deciding`.
- A `patches` object has: `id`, `by`, `model`, `harness`, `summary`, `builds_on` (all from the newest entry that has them, through `strip_invisible`, then `clip(_, 200)`, as `cb record` already cuts them), `pr`, `landed`, `verdict`, `value` (the newest non-null promotion value, else the newest non-null value), `first_at`, `last_at`, `attempts` (indexes into the newest-first attempts array, ascending), `built_on_by` (ids whose `builds_on` equals this id, in first-appearance order), `page`, `diff`.
- No change to `feeds/<slug>.json` or to any existing key of `challenges.json`.

- [ ] **Step 1: Write the failing tests** (in `data.rs`, on the fixture through `pages::challenge`):

```rust
fn aiken() -> Value {
    let repo = super::fixture::pq_repo();
    let mut patches = Vec::new();
    super::challenge(&repo.join("challenges"), &repo.join("none"), "aiken-lms", true, &mut patches).unwrap()
}

#[test]
fn every_patch_gets_its_verdict_and_lineage() {
    let c = aiken();
    let by_id = |id: &str| c["patches"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    for (id, v) in [("alice-prefix-once", "former_record"), ("bob-constant", "failed_checks"),
                    ("carol-bitwise-digits", "former_record"), ("dave-tidy", "valid"), ("alice-unrolled", "record"),
                    ("erin-kc-appends", "rejected"), ("mallory-xss", "valid"), ("frank-w-batch", "deciding")] {
        assert_eq!(by_id(id)["verdict"], v, "{id}");
    }
    assert_eq!(c["patches"].as_array().unwrap().len(), 8);
    assert_eq!(by_id("alice-prefix-once")["built_on_by"], json!(["carol-bitwise-digits", "dave-tidy"]));
    assert_eq!(by_id("alice-unrolled")["built_on_by"], json!(["erin-kc-appends", "frank-w-batch"]));
    assert_eq!(by_id("bob-constant")["landed"], false);
    assert_eq!(by_id("bob-constant")["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(by_id("alice-unrolled")["value"], 1.3418);
    assert_eq!(by_id("alice-unrolled")["page"], "aiken-lms/s/alice-unrolled.html");
    assert_eq!(by_id("erin-kc-appends")["diff"], Value::Null);
}

#[test]
fn runs_are_public_numbers_only() {
    let c = aiken();
    let promo = c["attempts"].as_array().unwrap().iter()
        .find(|a| a["submission"] == "alice-unrolled" && a["status"] == "promoted").unwrap();
    let run = &promo["runs"][0];
    assert_eq!(run["metrics"]["script_bytes"], 1672);
    assert_eq!(run["metrics"]["fits_tx"], true);
    assert_eq!(run["metrics"]["guard"], "pass");
    assert_eq!(run["paired_ratio"], 1.0);
    assert!(run.get("verify_detail").is_none() && run.get("host_policy").is_none());
    let m = public_metrics(&json!({"ok": 1, "Bad": 2, "nan": f64::NAN, "s": "<b>", "long": "a".repeat(30), "w": "pass"}));
    assert_eq!(serde_json::Value::Object(m), json!({"ok": 1, "w": "pass"}));
    assert_eq!(public_runs(&json!({"runs": [{"seed": "12 3", "value": 1.0}]}))[0]["seed"], Value::Null);
    assert_eq!(public_runs(&json!({})), json!([]));
}

#[test]
fn attempt_pages_only_for_safe_keys() {
    let commit = "a".repeat(40);
    assert_eq!(attempt_page("t", true, &json!({"submission": "bob-x"})).as_deref(), Some("t/s/bob-x.html"));
    assert_eq!(attempt_page("t", true, &json!({"submission": "../x"})), None);
    assert_eq!(attempt_page("t", false, &json!({"commit": commit})), Some(format!("t/s/{commit}.html")));
    assert_eq!(attempt_page("t", false, &json!({"commit": "HEAD"})), None);
    assert_eq!(attempt_page("t", true, &json!({"submission": "baseline"})), None);  // the baseline has no page
}

#[test]
fn in_place_attempts_gain_runs_and_pages_but_no_patches() {
    let dir = crate::pipeline::tests::repo();
    let root = dir.join("challenges");
    crate::pipeline::tests::record_baseline(&root);
    let mut p = Vec::new();
    let c = super::challenge(&root, &root.join("none"), "toy", true, &mut p).unwrap();
    assert!(c.get("patches").is_none());
    assert!(c["attempts"][0]["runs"].is_array());
}
```

In the fixture, `script_bytes` = 1852 − 60 × generation, where the generation is the depth from `baseline` along `builds_on` (an unknown parent counts as depth 0, so mallory-xss is generation 1). alice-unrolled is generation 3 (alice-prefix-once, carol-bitwise-digits, alice-unrolled): 1672.

- [ ] **Step 2: Run** `cargo test -p cb every_patch_gets runs_are_public attempt_pages in_place_attempts_gain`. Expected: FAIL.
- [ ] **Step 3: Implement** `data.rs`, and call it from `pages::challenge()`. `landed` is `|id| landed_patch(&dir, id).is_some()`. `current_record_id` is `current_record(&results)` → `submission`. The baseline entry gets `runs` too, but no `page`.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass, including `in_place_feed_rows_carry_no_submission_fields` and the other feed tests, untouched.
- [ ] **Step 5: Commit** `site: public runs, patch verdicts and lineage in challenges.json`.

---

### Task 4: Data: hub, closed challenges, threat model, agent briefs

**Files:**
- Create: `crates/cb/src/pages/brief.rs`
- Modify: `crates/cb/src/pages/data.rs`, `crates/cb/src/pages.rs` (`write`), `crates/cb/src/feed.rs` (`build` passes `base_url`; the existing test at `feed.rs` "The site lists open challenges only" keeps passing)

**Interfaces:**
- Consumes: `config::{load, repo_root, SiteConfig}`, `data::patches`.
- Produces:
  ```rust
  // pages.rs
  pub fn write(root: &Path, out: &Path, feeds: &[String], generated_at: &str, base_url: &str) -> Result<(), String>;
  // data.rs
  /// THREAT_MODEL.md: each "## " section's title (number prefix dropped) and its "- " bullets as plain() text,
  /// each clipped to 600; ≤ 8 sections, ≤ 8 items each. [] if the file is missing.
  pub(crate) fn threat_model(dir: &Path) -> Value;
  /// The n newest non-baseline attempts across challenges: {slug, at, by, submission?, stage, status, value, page?}.
  pub(crate) fn activity(challenges: &[Value], n: usize) -> Vec<Value>;
  /// site.toml's upcoming list minus any slug already listed (warns "site.toml: upcoming <slug> is already listed").
  pub(crate) fn upcoming(cfg: &SiteConfig, listed: &[&str]) -> Vec<Value>;
  // brief.rs
  pub(crate) fn challenge_brief(c: &Value, cfg: &SiteConfig, base_url: &str) -> String;
  pub(crate) fn site_brief(data: &Value, cfg: &SiteConfig, base_url: &str) -> String;
  ```
- `challenges.json` gains top-level `site` (`{title, intro, repo, accent, accent_dark}`, where `repo` is null unless `public_repo`), `upcoming` and `activity` (n = 15). Each challenge gains `page` (`"<slug>/index.html"`), `agent` (`"<slug>/agent.md"`) and `threat_model`. Closed challenges are now listed (status `open` or `closed`; drafts stay out).
- `write` also writes `agent.md` and `<slug>/agent.md`. A slug that fails `patch::is_id` gets no page directory and prints `site: <slug>: not a page-safe slug`. Every existing challenge slug passes.
- A brief contains: `# <title>`, the one line, `Record: <value> by <login> (<id>)`, `To set a record: <metric> ≥/≤ <bar>`, the enter commands (Task 9's `enter_commands`, added now as a `brief.rs` function `enter_commands(c, cfg) -> Vec<String>` that Task 9 reuses), the limits, the links `<base>/<slug>/index.html`, `<base>/feeds/<slug>.json`, then `PROMPT.md` verbatim under `## Prompt`. Logins appear only if they match `^[A-Za-z0-9-]{1,39}$` and ids only if they pass `patch::is_id`; otherwise the brief says `(see the page)`. No summary, model, harness, builds_on, notes or reason text, ever.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn hub_data_lists_upcoming_activity_and_site() {
    let repo = super::fixture::pq_repo();
    let out = crate::paths::scratch("hub-data");
    super::write(&repo.join("challenges"), &out, &["aiken-lms".into()], "2026-12-05T00:00:00Z", "https://x.io/pq").unwrap();
    let d: Value = serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap()).unwrap();
    assert_eq!(d["site_schema_version"], 1);
    assert_eq!(d["site"]["title"], "Cardano post-quantum challenges");
    assert_eq!(d["site"]["repo"], "Ryun1/cardano-pq-challenges");
    assert_eq!(d["upcoming"].as_array().unwrap().iter().map(|u| u["slug"].as_str().unwrap()).collect::<Vec<_>>(),
               ["plutus-slh-dsa", "zkposp-guest-cycles"]);
    assert_eq!(d["activity"].as_array().unwrap().len(), 15);
    assert_eq!(d["activity"][0]["submission"], "bob-constant");      // entry 17, newest
    assert_eq!(d["activity"][0]["page"], "aiken-lms/s/bob-constant.html");
    let c = &d["challenges"][0];
    assert_eq!(c["page"], "aiken-lms/index.html");
    assert_eq!(c["threat_model"][0]["items"].as_array().unwrap().len(), 2);
    assert!(out.join("aiken-lms/agent.md").exists() && out.join("agent.md").exists());
}

#[test]
fn a_brief_carries_no_submission_text() {
    let repo = super::fixture::pq_repo();
    let out = crate::paths::scratch("brief");
    super::write(&repo.join("challenges"), &out, &["aiken-lms".into()], "t", "https://x.io/pq").unwrap();
    let b = std::fs::read_to_string(out.join("aiken-lms/agent.md")).unwrap();
    assert!(b.contains("Record: 1.3418 by alice (alice-unrolled)"), "{b}");
    assert!(b.contains("≥ 1.3553"), "{b}");
    assert!(b.contains("https://x.io/pq/aiken-lms/index.html") && b.contains("https://x.io/pq/feeds/aiken-lms.json"));
    assert!(b.contains("cb work aiken-lms"));
    for bad in ["onerror", "javascript:", "unroll the Winternitz", "<b>", "\u{202E}", "claude-fable"] {
        assert!(!b.contains(bad), "{bad}");
    }
}

#[test]
fn closed_challenges_are_listed_and_drafts_are_not() {
    let repo = super::fixture::pq_repo();
    let toml = repo.join("challenges/aiken-lms/challenge.toml");
    let t = std::fs::read_to_string(&toml).unwrap().replace("status = \"open\"", "status = \"closed\"");
    std::fs::write(&toml, t).unwrap();
    let out = crate::paths::scratch("closed");
    super::write(&repo.join("challenges"), &out, &[], "t", "https://x").unwrap();
    let d: Value = serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap()).unwrap();
    assert_eq!(d["challenges"][0]["state"], "closed");
}
```

- [ ] **Step 2: Run** `cargo test -p cb hub_data a_brief_carries closed_challenges`. Expected: FAIL.
- [ ] **Step 3: Implement.** Activity sorts by `at` descending, and breaks ties by results order (later first). The bar text in the brief uses Task 8's rounding rule: away from the record, at the challenge's decimals. Put `decimals` and `target_text` in `pages/num.rs` now (see Task 8 Interfaces), and test them there in Task 8.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: Commit** `site: hub data, closed challenges, threat model and agent briefs`.

---

### Task 5: The escaping module and the link allowlist

**Files:**
- Create: `crates/cb/src/pages/html.rs`

**Interfaces:**
- Produces:
  ```rust
  /// Markup. Only this module's functions make one; there is no From<String>.
  #[derive(Clone, Default, Debug, PartialEq)] pub(crate) struct Html(String);
  impl Html { pub fn as_str(&self) -> &str; pub fn push(&mut self, h: Html); pub fn is_empty(&self) -> bool;
              pub fn concat(parts: impl IntoIterator<Item = Html>) -> Html; }
  impl std::fmt::Display for Html
  /// Fixed markup written in cb's source: a &'static str only.
  pub(crate) fn lit(s: &'static str) -> Html;
  /// Escapes & < > " ' (trusted text: cb's own words, maintainer files).
  pub(crate) fn text(s: &str) -> Html;
  /// Submission text: strip_invisible, then escape, then <bdi>…</bdi>.
  pub(crate) fn untrusted(s: &str) -> Html;
  /// Notes and diff lines: escape; each patch::is_invisible char becomes <span class="inv" title="U+XXXX">U+XXXX</span>.
  pub(crate) fn visible(s: &str) -> Html;
  /// An element. Attribute names are &'static str; values are escaped. `body` is markup.
  pub(crate) fn el(tag: &'static str, attrs: &[(&'static str, &str)], body: Html) -> Html;
  #[derive(Clone, Debug, PartialEq)] pub(crate) struct Href(String);   // private field
  #[derive(Clone, Debug)] pub(crate) struct Repo(String);
  impl Repo { pub fn parse(s: &str) -> Option<Repo>; }                 // same rule as site.toml repo
  impl Href {
      /// A path from the site root ("aiken-lms/s/x.html", "feeds/x.json"), seen from a page `depth` dirs deep.
      /// Some only if every char is [a-z0-9._/-], no segment is "" "." or "..", and it doesn't start with "/".
      pub fn internal(path: &str, depth: usize) -> Option<Href>;
      pub fn pr(repo: &Repo, n: u64) -> Href;
      pub fn commit(repo: &Repo, sha: &str) -> Option<Href>;              // 40 hex only
      pub fn user(login: &str) -> Option<Href>;                           // ^[A-Za-z0-9-]{1,39}$
      pub fn blob(repo: &Repo, path: &str) -> Option<Href>;               // main branch; path as in internal()
      pub fn github(url: &str) -> Option<Href>;                           // site.toml links: same rule as config
      pub fn absolute(base_url: &str, path: &str) -> Option<Href>;        // base http(s), path as internal()
      pub fn fragment(id: &'static str) -> Href;                          // "#attempts"
      pub fn as_str(&self) -> &str;
  }
  /// <a href> when Some (with rel="noopener noreferrer" for https), else <span>.
  pub(crate) fn a(href: Option<&Href>, body: Html) -> Html;
  ```

- [ ] **Step 1: Write the failing test.**

```rust
#[test]
fn html_escapes_and_links_only_through_the_allowlist() {
    assert_eq!(text("<a href=\"x\">&'").as_str(), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
    assert_eq!(untrusted("a\u{202E}<b>").as_str(), "<bdi>a&lt;b&gt;</bdi>");
    assert_eq!(visible("x\u{202E}y").as_str(), "x<span class=\"inv\" title=\"U+202E\">U+202E</span>y");
    assert_eq!(el("td", &[("data-label", "\"><script>")], text("v")).as_str(),
               "<td data-label=\"&quot;&gt;&lt;script&gt;\">v</td>");
    assert_eq!(Href::internal("aiken-lms/s/alice-x.html", 2).unwrap().as_str(), "../../aiken-lms/s/alice-x.html");
    assert_eq!(Href::internal("index.html", 0).unwrap().as_str(), "index.html");
    for bad in ["/etc", "../x", "a/../b", "a//b", "javascript:alert(1)", "A.html", "a b", "a?b", ""] {
        assert_eq!(Href::internal(bad, 1), None, "{bad}");
    }
    let repo = Repo::parse("Ryun1/cardano-pq-challenges").unwrap();
    assert_eq!(Href::pr(&repo, 7).as_str(), "https://github.com/Ryun1/cardano-pq-challenges/pull/7");
    assert_eq!(Href::commit(&repo, "HEAD"), None);
    assert_eq!(Href::user("alice").unwrap().as_str(), "https://github.com/alice");
    for bad in ["a/b", "javascript:x", "", "x\u{202E}"] { assert_eq!(Href::user(bad), None, "{bad}"); }
    assert_eq!(Href::github("javascript:alert(1)"), None);
    assert_eq!(Href::github("https://github.com.evil.io/x"), None);
    assert_eq!(Href::absolute("https://ryun1.github.io/pq/", "aiken-lms/index.html").unwrap().as_str(),
               "https://ryun1.github.io/pq/aiken-lms/index.html");
    assert_eq!(Href::absolute("javascript:x", "a"), None);
    assert_eq!(a(None, text("t")).as_str(), "<span>t</span>");
    assert!(Repo::parse("a/b/c").is_none());
}
```

- [ ] **Step 2: Run** `cargo test -p cb html_escapes`. Expected: FAIL.
- [ ] **Step 3: Implement** `html.rs`. `el` panics in debug if a tag or attribute name is not `[a-z0-9-]+`, which is a programming error, never data. It refuses `href`/`src` as plain attributes (debug assert): those come only through `a()` and `Href`.
- [ ] **Step 4: Run** `cargo test -p cb html_escapes`. Expected: PASS.
- [ ] **Step 5: Commit** `site: one escaping module and a link allowlist`.

---

### Task 6: Multi-page structure, sub-path links and 404

Replace the single `index.html` with a hub, a page per listed challenge and a page per attempt page key. Each is a valid page with a breadcrumb and an `<h1>`, and Tasks 7–11 fill them in. Research challenges keep today's app for now: their page loads `app.js` with the embedded data, until Task 10.

**Files:**
- Create: `crates/cb/src/pages/layout.rs`
- Modify: `crates/cb/src/pages.rs` (`write`, `index_html` replaced by `layout::page`; the test `embedded_json_cannot_close_the_script` moves to `layout::embed_json`)

**Interfaces:**
- Consumes: `html::*`, `config::SiteConfig`.
- Produces:
  ```rust
  pub(crate) struct Shell<'a> {
      pub cfg: &'a SiteConfig, pub depth: usize, pub title: String,
      pub crumbs: Vec<(String, Option<Href>)>,     // last one is the current page, no href
      pub scripts: &'static [&'static str],         // under assets/, e.g. &["lib.js", "enhance.js"]
      pub data: Option<Value>,                      // embedded as <script id="site-data" type="application/json">
      pub alternates: Vec<(&'static str, Href)>,    // (mime, href): challenges.json, agent.md
      pub generated_at: String,
  }
  pub(crate) fn page(shell: &Shell, main: Html) -> String;
  pub(crate) fn not_found(cfg: &SiteConfig, base_url: &str) -> String;
  pub(crate) fn embed_json(v: &Value) -> String;                       // today's `embed`
  #[cfg(test)] pub(crate) fn check_links(out: &Path) -> Vec<String>;  // every problem found
  /// Test helpers, used by Tasks 7–14: builds the Task 2 fixture with feed::build into scratch dir `name`
  /// (base "https://ryun1.github.io/cardano-pq-challenges", at "2026-12-05T00:00:00Z"); returns (out, challenges.json).
  #[cfg(test)] pub(crate) fn fixture_site(name: &str) -> (PathBuf, Value);
  /// Every .html file under `dir`, sorted.
  #[cfg(test)] pub(crate) fn walk_html(dir: &Path) -> Vec<PathBuf>;
  ```
- The page skeleton is: `<!doctype html>`, `<html lang="en">`, meta charset, viewport, `color-scheme`, `<meta name="description">` (the challenge's one line, or the site intro), the title, `<link rel="icon" href="data:,">`, the preload of the font, the stylesheet, and the accent `<style>`. The accent style is `:root{--accent:<accent>}` and `@media (prefers-color-scheme: dark){:root:not([data-theme=light]){--accent:<accent_dark>}}` plus `:root[data-theme=dark]{--accent:<accent_dark>}`; both values are already validated `#rrggbb`. The body holds a skip link `<a class="skip" href="#main">Skip to content</a>`, `<header>` (the site title linking to the hub, and the theme button `hidden` until JS), `<nav aria-label="Breadcrumb">`, `<main id="main" tabindex="-1">`, and `<footer>` (the data links, the repo link if public, `Generated <time datetime>`). Scripts load with `defer`.
- `check_links` scans every `.html` file under `out` for `href="…"` and `src="…"`. Each value must be either a `#fragment` that some element on that page carries as an `id`; or `https://github.com/` followed by `[A-Za-z0-9._/-]+`; or `data:,`; or a relative path that doesn't start with `/` and, joined to the file's directory, names an existing file (not a directory) inside `out`. `404.html` is exempt from the relative rule and must use only absolute `base_url` links.
- `write` removes `out/<slug>/` for every listed and upcoming slug before writing, so stale submission pages go. It keeps today's `diffs/` reset.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn every_link_resolves_under_a_sub_path() {
    let repo = super::fixture::pq_repo();
    let out = crate::paths::scratch("links");
    crate::feed::build(&repo.join("challenges"), &out, "https://ryun1.github.io/cardano-pq-challenges", "2026-12-05T00:00:00Z").unwrap();
    for p in ["index.html", "404.html", "aiken-lms/index.html", "aiken-lms/s/alice-unrolled.html",
              "aiken-lms/s/bob-constant.html", "aiken-lms/s/mallory-xss.html", "assets/style.css"] {
        assert!(out.join(p).is_file(), "{p}");
    }
    assert_eq!(check_links(&out), Vec::<String>::new());
    let nf = std::fs::read_to_string(out.join("404.html")).unwrap();
    assert!(nf.contains("href=\"https://ryun1.github.io/cardano-pq-challenges/index.html\""));
    for f in walk_html(&out) {          // test helper: every .html path under out
        let t = std::fs::read_to_string(&f).unwrap();
        assert!(!t.contains("href=\"/") && !t.contains("src=\"/"), "{}", f.display());
    }
}

#[test]
fn the_builders_challenges_still_generate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
    let out = crate::paths::scratch("builder-site");
    crate::feed::build(&root, &out, "https://ryun1.github.io/auto-research-challenges", "2026-12-05T00:00:00Z").unwrap();
    let ledger = std::fs::read_to_string(out.join("ledger-cbor/index.html")).unwrap();
    assert!(ledger.contains("<h1>") && ledger.contains("ledger"));
    let coin = std::fs::read_to_string(out.join("coin-select/index.html")).unwrap();
    assert!(coin.contains("Cardano UTxO coin selection"));
    let hub = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(hub.contains("ledger-cbor/index.html") && hub.contains("coin-select/index.html"));
    assert_eq!(check_links(&out), Vec::<String>::new());
    // the builder's site.toml: no links into its private repo
    assert!(!hub.contains("href=\"https://github.com/Ryun1/auto-research-challenge-builder"));
}

#[test]
fn check_links_finds_broken_ones() {
    let out = crate::paths::scratch("links-bad");
    std::fs::create_dir_all(out.join("a")).unwrap();
    std::fs::write(out.join("a/index.html"), "<a href=\"/x\">x</a><a href=\"../b/index.html\">b</a><a href=\"#nope\">n</a><a href=\"javascript:x\">j</a><a href=\"../a\">d</a>").unwrap();
    assert_eq!(check_links(&out).len(), 5);
}
```

- [ ] **Step 2: Run** `cargo test -p cb every_link_resolves the_builders_challenges check_links_finds`. Expected: FAIL.
- [ ] **Step 3: Implement** `layout.rs` and the new `write`. The placeholder hub lists each challenge as a link with its title. A placeholder challenge page has the `<h1>` title and, for research, today's app mounted (`<div id="app">`, `app.js`, embedded data). A placeholder submission page has an `<h1>` with the id or the short commit. Old hash links are handled in Task 12.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass. Update `feed_from_a_recorded_challenge`'s assertion `html.contains("assets/app.js")` to `html.contains("assets/style.css")`, which is the only change to an existing assertion.
- [ ] **Step 5: By eye.** `cargo test -p cb write_fixture_site -- --ignored --nocapture`. Open the printed `index.html` and follow every link down to a submission page and back up through the breadcrumbs. No link may show a directory listing or a missing file.
- [ ] **Step 6: Commit** `site: static pages per challenge and submission, relative links, 404`.

---

### Task 7: The hub

**Files:**
- Create: `crates/cb/src/pages/hub.rs`, `crates/cb/src/pages/num.rs` (if Task 4 has not created it)

**Interfaces:**
- Consumes: `challenges.json` data (`Value`), `SiteConfig`, `html`, `num`.
- Produces: `pub(crate) fn hub(data: &Value, cfg: &SiteConfig) -> Html` (the `<main>` content).
- Sections, in order, with these ids and headings: the intro (`<h1>` is `cfg.title`, then the intro paragraph). `#how` "How entering works": an `<ol>` of 7 steps when any listed challenge is patch mode (`Fork the repository`, `Run cb work <slug>`, `Edit the copy in work/<slug>/`, `Run cb patch to write your patch file`, `Open a pull request that adds only that file`, `CI scores it and comments; a patch that verifies is landed on main`, `Two runs on main with fresh seeds decide whether it is the record`); otherwise 4 steps for in-place. `#open` "Open": one `<article>` per open or pending challenge. `#upcoming` "Upcoming": omitted when empty. `#closed` "Closed": omitted when empty. `#activity` "Recent activity": a table with columns When, Challenge, Who, Submission, Outcome, Value. When nothing is listed or upcoming, one paragraph: `No challenges are open yet.`
- An open row has: the title linked to its page; the one line; `Record` with the value and unit text (`num::value_text`); `Next record needs` with `num::target_text`; `held by` the login (`untrusted`); `<n> attempts by <m> people`; the last activity as `<time datetime>` with absolute UTC text. A pending row says `Opening: the baseline run on main sets the bar.` An upcoming row has its title (linked if `link`), its one line, and `Not open yet. <when>`.
- Outcome words and glyphs, used everywhere (`num::outcome(stage, status) -> (&'static str glyph, &'static str word, &'static str class)`): baseline → `◆`, `Baseline`, `base`; promoted → `▲`, `Record`, `good`; valid_claim_better at pr → `◌`, `Claims a record`, `wait`; valid_not_promoted → `●`, `Valid, not a record`, `plain`; rejected at pr → `✕`, `Failed checks`, `bad`; rejected at promotion → `✕`, `Rejected on main`, `bad`; infra_failed → `!`, `Run failed`, `warn`. Each renders as `<span class="out out-<class>"><span aria-hidden="true">glyph</span> word</span>`.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn the_hub_states_records_and_upcoming() {
    let (out, _) = fixture_site("hub");          // helper in layout tests: builds the fixture site, returns (dir, data)
    let h = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(h.contains("<h1>Cardano post-quantum challenges</h1>"));
    assert!(h.contains("aiken-lms/index.html"));
    assert!(h.contains("1.3418") && h.contains("≥ 1.3553"));
    assert!(h.contains("9 attempts by 7 people"), "{h}");
    assert!(h.contains("SLH-DSA-SHA2-128s verification in Plutus V3") && h.contains("Not open yet. After aiken-lms"));
    assert!(h.contains("https://github.com/Ryun1/auto-research-challenge-builder/issues/121"));
    assert!(h.contains("Run cb work"));
    assert_eq!(h.matches("<h1").count(), 1);
}

#[test]
fn a_hub_with_nothing_open() {
    let root = crate::paths::scratch("hub-empty").join("challenges");
    std::fs::create_dir_all(&root).unwrap();
    let out = root.parent().unwrap().join("out");
    super::write(&root, &out, &[], "2026-12-05T00:00:00Z", "https://x").unwrap();
    let h = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(h.contains("No challenges are open yet."));
    for bad in ["NaN", "undefined", ">null<", "Recent activity"] { assert!(!h.contains(bad), "{bad}"); }
}
```

The attempt count is the number of `pr`-stage entries (a submission attempt is a PR run; promotion entries are decisions): the fixture has 9. People are the distinct `by` values over non-baseline entries: alice, bob, carol, dave, erin, mallory, frank = 7.

- [ ] **Step 2: Run** `cargo test -p cb the_hub_states a_hub_with_nothing`. Expected: FAIL.
- [ ] **Step 3: Implement** `hub.rs` and the `num.rs` functions it needs (`value_text`, `target_text`, `outcome`, `utc(iso) -> String` giving `2026-12-04 13:00 UTC`, or the input escaped if it is not an ISO time).
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye.** Open the fixture's `index.html` and the builder site's: the record number is the largest text in each row, upcoming rows read as not open, and nothing says "undefined".
- [ ] **Step 6: Commit** `site: the hub`.

---

### Task 8: Challenge page, part 1: the bar, progress, leaderboard, measured values

**Files:**
- Create: `crates/cb/src/pages/challenge.rs`, `crates/cb/src/pages/chart.rs`
- Modify: `crates/cb/src/pages/num.rs`

**Interfaces:**
- Produces:
  ```rust
  // num.rs (port of today's app.js decimalsFor / fmt / targetText / pct)
  /// 3 for a maximised "speedup" metric; else 4 if any baseline/record/to_beat/attempt value is not whole; else 0.
  pub(crate) fn decimals(c: &Value) -> usize;
  /// "1.3418", "1.607×" (speedup), "41" (whole). "–" for None.
  pub(crate) fn value_text(c: &Value, v: Option<f64>) -> String;
  /// "≥ 1.3553" / "> …" / "≤ …" / "< …": to_beat rounded away from the record at `decimals`. None without to_beat.
  pub(crate) fn target_text(c: &Value) -> Option<String>;
  /// "+34.18%" / "−2.00%" / "±0.00%" (better-signed: positive means better in the challenge's direction).
  pub(crate) fn gain_text(c: &Value, v: f64, base: f64) -> String;
  // chart.rs
  pub(crate) enum ChartSize { Wide, Narrow }          // 720×260, 360×240
  /// Step line of records, hollow dots for other scored attempts, ticks for failures; None if no baseline.
  pub(crate) fn record_chart(c: &Value, size: ChartSize) -> Option<Html>;
  /// The bar on a scale: baseline, each record, the bar. None if no baseline.
  pub(crate) fn ruler(c: &Value) -> Option<Html>;
  // challenge.rs
  pub(crate) fn challenge_page(c: &Value, data: &Value, cfg: &SiteConfig) -> Html;   // grows in Task 9
  ```
- `#bar` section: `<p class="bar-lead">To set a record</p>`, the bar number (`target_text`) in `<p class="bar-value">`, and the metric phrase (the label from `context.metrics` whose key equals `metric`, else the `metric` key; then `higher is better` or `lower is better`). Then a `<dl>` with `Record`, `Held by` (login with `untrusted`, then id linked to its page), `Since` (`<time>`), `On the baseline` (`gain_text`), and `Minimum step` (`1% past the record`, from `min_improvement_bips`; `any improvement` when 0). Then the ruler. Pending: the lead is `The bar is set by the first run on main.` with no number. Closed: the lead is `Closed. Final record` with the record value.
- `#progress` "Progress": both SVG sizes (`class="chart chart-wide"` / `chart-narrow`), each `role="img"` with an `aria-label` that states the baseline, the record, the bar and the count of records, followed by `<p class="chart-note">` with the same sentence as text. Every point has a `<title>`: outcome word, value, id or login, UTC time. Failure ticks sit in a band under the x axis labelled `failed checks` (text in the SVG). The y ticks use the 1-2-5 rule from today's `drawChart`, and better is always up.
- `#board` "Leaderboard": a table of promoted rows (from `board`) with the columns Rank, Value, On the baseline, Who, Submission, Model, Harness, Date. Model and harness use `untrusted`, and `—` when empty.
- `#measured` "Measured": when `context.metrics` exists, a table with the columns Measure, Baseline, Record, Change, Better. The values are the mean over the entry's runs of `runs[].metrics[key]`. A boolean prints `yes`/`no` and gets no change. Numbers ≥ 1e6 print with thin-space thousands separators (`3 383 000 000`). When the metrics are absent, a `<details><summary>All measured values</summary>` with the record's run-1 metrics as a two-column table. When no run carries metrics, the section is left out.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn the_bar_states_the_number_to_beat() {
    let (out, _) = fixture_site("bar");
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    assert!(p.contains("<p class=\"bar-value\">≥ 1.3553</p>"), "{p}");
    assert!(p.contains("Fee ratio vs the reference") && p.contains("higher is better"));
    assert!(p.contains("+34.18%") && p.contains("1% past the record"));
    assert!(p.contains("href=\"../aiken-lms/s/alice-unrolled.html\""));
    assert!(p.contains("class=\"chart chart-wide\"") && p.contains("class=\"chart chart-narrow\""));
    assert!(p.contains("failed checks"));
    assert!(p.contains("<th scope=\"col\">Measure</th>"));
    assert!(p.contains("Script size") && p.contains("1852") && p.contains("1672"));
    assert!(p.contains("Fits one transaction") && p.contains(">yes<"));
}

#[test]
fn number_formatting_matches_the_old_page() {
    let speed = json!({"direction": "maximise", "metric": "speedup", "to_beat": 1.6229650533555537,
                       "min_improvement_bips": 100, "record": {"value": 1.6068960924312412}});
    assert_eq!(decimals(&speed), 3);
    assert_eq!(value_text(&speed, Some(1.6068960924312412)), "1.607×");
    assert_eq!(target_text(&speed).as_deref(), Some("≥ 1.623×"));
    let mini = json!({"direction": "minimise", "metric": "length", "to_beat": 40.0, "min_improvement_bips": 0,
                      "baseline": {"value": 41.0}});
    assert_eq!(target_text(&mini).as_deref(), Some("< 40"));
    assert_eq!(gain_text(&mini, 40.0, 41.0), "+2.44%");
    assert_eq!(value_text(&mini, None), "–");
}

#[test]
fn a_pending_challenge_says_what_happens_next() {
    let repo = super::fixture::pq_repo();
    let r = repo.join("challenges/aiken-lms/results.jsonl");
    std::fs::write(&r, "").unwrap();
    let out = crate::paths::scratch("pending");
    crate::feed::build(&repo.join("challenges"), &out, "https://x", "2026-12-05T00:00:00Z").unwrap();
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    assert!(p.contains("The bar is set by the first run on main."));
    assert!(!p.contains("<svg"));
    for bad in ["NaN", "undefined", ">null<", "Infinity"] { assert!(!p.contains(bad), "{bad}"); }
    assert_eq!(check_links(&out), Vec::<String>::new());
}
```

- [ ] **Step 2: Run** `cargo test -p cb the_bar_states number_formatting a_pending_challenge`. Expected: FAIL.
- [ ] **Step 3: Implement.** All coordinates are rounded to 0.1 so the output is deterministic. The chart draws its time axis from the first point to `generated_at`. A single record point still draws a flat line to now.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye.** On the fixture's `aiken-lms/index.html` and the builder's `ledger-cbor/index.html`: the bar number is the first number read; the step line rises at 12-01, 12-02 and 12-03; frank's and dave's hollow dots and two failure ticks are visible; the ledger-cbor numbers read `1.607×`.
- [ ] **Step 6: Commit** `site: challenge page bar, progress chart, leaderboard and measured values`.

---

### Task 9: Challenge page, part 2: enter, attempts, lineage, judging, context

**Files:**
- Create: `crates/cb/src/pages/lineage.rs`
- Modify: `crates/cb/src/pages/challenge.rs`, `crates/cb/src/pages/brief.rs` (`enter_commands`)

**Interfaces:**
- Consumes: `brief::enter_commands(c, cfg) -> Vec<String>`.
- Produces: `pub(crate) fn lineage(c: &Value, depth: usize) -> Option<Html>` (None unless `patches` exists).
- Patch-mode `enter_commands`, with `<owner/name>` from `cfg.repo` (omitted when `repo` is None):
  ```
  gh repo fork <owner/name> --clone && cd <name>
  <each cfg.setup line>
  cb work <slug>
  # edit work/<slug>/, then write and check the patch:
  cb patch <slug> --id <your-login>-<name> --summary "what you changed"
  cb score <slug> --patch challenges/<slug>/submissions/<your-login>-<name>.patch
  git add challenges/<slug>/submissions/<your-login>-<name>.patch && git commit -m "<slug>: <name>" && git push
  gh pr create --fill
  ```
  In-place and research challenges have no commands: the steps come from `submit_steps`, as today.
- `#enter` "Enter": the lead sentence (today's mode-aware text from `app.js` `enter()`, moved here word for word); the commands in one `<pre><code id="enter-cmds">` with `<button class="copy" data-copy="enter-cmds" hidden>Copy commands</button>`; the steps `<ol>`; the agent prompt in `<pre id="agent-prompt">` with a `Copy agent prompt` button, then `Or give your agent one line:` and `<code>Read <base>/<slug>/agent.md and follow it.</code>`; `#limits` "Limits" as a `<dl>`: Editable, Patch file, Patched tree, Ids, Applies to, Builds-on. The Builds-on value is `Declared by you for the lineage; never checked.` A closed challenge shows `This challenge is closed to new submissions.` and no commands.
- `#attempts` "Attempts": one table row per non-baseline attempt, newest first, carrying `data-status="<class>"` and `data-by="<login, stripped>"`. The columns are When, Who, Submission (linked to its page), Stage (`PR check` / `Decision on main`), Outcome, Value, Why (the public reason category, `untrusted`). Above the table is `<form class="filters" hidden>`, which Task 12 fills.
- `#lineage` "Lineage": nested `<ul class="chain">` from `baseline`. Each `<li>` holds the id link, the login, the outcome span and the value. Children come in first-appearance order. A cycle or a parent seen twice is not followed again. Ids whose `builds_on` is neither `baseline` nor a known id go under a final `<li>` reading `Builds on a submission not in this record`, and each shows its declared parent as `untrusted` text, never a link.
- `#judging` "How it is judged": for patch mode, an `<ol>` of 6 steps (`The gate checks the pull request adds one patch file and nothing else.`, `CI applies it to the frozen baseline and scores it once: a claim.`, `A patch that verifies is landed on main; one that fails stays open for another push.`, `On main, two independent runs with fresh seeds score it against the current record.`, `It becomes the record only if both runs clear the bar.`, `A patch rejected on main is removed.`). Then `#gate-rules`: the 8 rules from `docs/pipeline.md` "Gate rules", one line each. Then a `<dl>` with Statistic and Pairing (from the feed's `bar`), Runner, Inputs (`Salted per run` / `Fixed`), Large jumps (`Promoted automatically; the verifier's checks are the only guard.`, patch mode only). Then `#not-checked` "What this does not check": the `threat_model` sections as `<h3>` + `<ul>`, the `context.cautions`, and `Read the full threat model`, linked with `Href::blob` when the repo is public. For in-place, the same structure with today's in-place wording.
- `#why` (context: stakes, flow, calls, levers, sources), `#targets` (Reference points) and `#data`: today's `contextSection`, `targetsSection` and footer data links, ported to static HTML with the same fields and words.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn enter_gives_copyable_commands_and_the_prompt() {
    let (out, _) = fixture_site("enter");
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    assert!(p.contains("gh repo fork Ryun1/cardano-pq-challenges --clone &amp;&amp; cd cardano-pq-challenges"));
    assert!(p.contains("scripts/get-cb.sh\ncb work aiken-lms"));
    assert!(p.contains("cb patch aiken-lms --id &lt;your-login&gt;-&lt;name&gt;"));
    assert!(p.contains("<pre id=\"agent-prompt\">") && p.contains("Read https://ryun1.github.io/cardano-pq-challenges/aiken-lms/agent.md and follow it."));
    assert!(p.contains("Declared by you for the lineage; never checked."));
}

#[test]
fn attempts_include_failures_with_reasons() {
    let (out, _) = fixture_site("attempts");
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    let rows = p.split("<tr data-status=").count() - 1;
    assert_eq!(rows, 16);
    assert!(p.contains("data-status=\"bad\" data-by=\"bob\""));
    assert!(p.contains(">verify failed<") && !p.contains("/home/runner"));
    assert!(p.contains("Failed checks") && p.contains("Rejected on main") && p.contains("Run failed"));
}

#[test]
fn lineage_is_a_tree_from_the_baseline() {
    let (out, _) = fixture_site("lineage");
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    let l = &p[p.find("id=\"lineage\"").unwrap()..];
    let pos = |s: &str| l.find(s).unwrap();
    assert!(pos("alice-prefix-once") < pos("carol-bitwise-digits") && pos("carol-bitwise-digits") < pos("alice-unrolled")
            && pos("alice-unrolled") < pos("erin-kc-appends"));
    assert!(l.contains("Builds on a submission not in this record"));
    let tail = &l[pos("Builds on a submission not in this record")..];
    assert!(tail.contains("mallory-xss") && tail.contains("javascript:alert(1)//../../index"));
    assert!(!l[..l.find("</section>").unwrap()].contains("href=\"javascript"));
}

#[test]
fn judging_says_what_is_not_checked() {
    let (out, _) = fixture_site("judging");
    let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
    assert!(p.contains("It becomes the record only if both runs clear the bar."));
    assert!(p.contains("Statefulness is the user&#39;s risk: a reused one-time key leaks."));
    assert!(p.contains("https://github.com/Ryun1/cardano-pq-challenges/blob/main/challenges/aiken-lms/THREAT_MODEL.md"));
}
```

The 16 attempt rows are the 17 entries minus the baseline.

- [ ] **Step 2: Run** `cargo test -p cb enter_gives attempts_include lineage_is judging_says`. Expected: FAIL.
- [ ] **Step 3: Implement.** Keep `submit_steps`, `prompt`, `public_reason` and `context` as they are; render their output.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye.** On the fixture page, select the commands with the mouse (JS is not added yet): they copy as runnable shell. On the builder's `ledger-cbor` page, Enter shows the SUBMITTING steps and the prompt, the attempts table lists its PR and promotion rows, and there is no lineage section.
- [ ] **Step 6: Commit** `site: challenge page enter, attempts, lineage and judging`.

---

### Task 10: Submission pages and the research page

**Files:**
- Create: `crates/cb/src/pages/submission.rs`, `crates/cb/assets/site/research.js`
- Modify: `crates/cb/src/pages.rs`, `crates/cb/src/pages/challenge.rs` (the research variant)
- Delete: `crates/cb/assets/site/app.js`

**Interfaces:**
- Consumes: `data::patches`, `diff` (Task 11 renders the notes and diff; this task puts a placeholder `<section id="diff">` holding only the raw link).
- Produces: `pub(crate) fn submission_page(c: &Value, key: &str, cfg: &SiteConfig) -> Option<Html>`. It returns None when `key` matches no patch id or attempt commit.
- Patch-mode page sections: the `<h1>` (the summary through `untrusted`, or the id when there is no summary), the id in `<p class="sub-id"><code>`, and the outcome span of the verdict. `#facts` is a `<dl>`: Author (`Href::user`), Pull request (`Href::pr`, only with a public repo and a numeric pr), Landed (`yes`/`no`), Model, Harness (`untrusted`, `—` if empty), First seen, Last activity, Builds on (a link if it is a known id, else `untrusted` text, and `baseline` as text), Built on by (links). `#verdict`: one sentence per verdict:
  - record → `Record: both runs on main cleared <bar before>.`
  - former_record → `Was the record until <next record id>.`
  - valid → `Valid on main, but not past the record by the minimum step.`
  - rejected → `Rejected on main: <reason category>. Its patch was removed.`
  - deciding → `Landed; waiting for the two runs on main.`
  - failed_checks → `Failed checks at the pull request: <reason category>. Not on main.`
  - run_failed → `The last run failed for reasons outside the submission; it will be retried.`
- `#runs`: one `<table>` per entry, oldest first, with the caption `<stage word>, <UTC time>: <outcome word>`. Its columns are Run, Value, Seed, Sandboxed, Paired ratio, then one column per labelled metric (or each public metric key when there are no labels). Missing values show `–`. `#diff` comes from Task 11. A never-landed id gets `<p>Not on main: only the summary is public.</p>`.
- In-place page, keyed by commit: the same shell, with `<h1>` `<stage word> <short commit>`. Facts: Author, Commit (`Href::commit` if the repo is public), Date. Then the verdict sentence for its status, runs, and the diff from `diffs/<slug>/<commit>.patch` when one exists.
- Research challenge page: the static header (title, summary, state), `#enter`, `#why`, `#targets`, a static table of `submissions` (id, direction, novelty, accepted at, by), and `<div id="research-app">` with the embedded data, loaded by `research.js`. `research.js` is today's `app.js` research code (`axisLabel` … `researchAside`, `drawMap`, `treeSection`, `renderSub` and their helpers, `el`/`svg`/`add`/`safeUrl`), mounted on `#research-app`, under the same rules (`textContent` and `setAttribute` only). The simple-challenge code is deleted.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn a_submission_page_tells_the_whole_story() {
    let (out, _) = fixture_site("sub");
    let p = std::fs::read_to_string(out.join("aiken-lms/s/alice-unrolled.html")).unwrap();
    assert!(p.contains("<h1><bdi>unroll the Winternitz chains</bdi></h1>"));
    assert!(p.contains("Record: both runs on main cleared"));
    assert!(p.contains("https://github.com/alice") && p.contains("https://github.com/Ryun1/cardano-pq-challenges/pull/5"));
    assert!(p.contains("carol-bitwise-digits.html") && p.contains("erin-kc-appends.html") && p.contains("frank-w-batch.html"));
    assert_eq!(p.matches("<table").count(), 3);           // pr claim, infra_failed, promoted
    assert!(p.contains("Run failed"));
    let bob = std::fs::read_to_string(out.join("aiken-lms/s/bob-constant.html")).unwrap();
    assert!(bob.contains("Not on main: only the summary is public."));
    assert!(bob.contains("Failed checks at the pull request: gate."));
    let frank = std::fs::read_to_string(out.join("aiken-lms/s/frank-w-batch.html")).unwrap();
    assert!(frank.contains("Landed; waiting for the two runs on main."));
}

#[test]
fn a_submission_page_survives_missing_fields() {
    let repo = super::fixture::pq_repo();
    let root = repo.join("challenges");
    std::fs::remove_file(root.join("aiken-lms/submissions/alice-unrolled.patch")).unwrap();
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(root.join("aiken-lms/results.jsonl")).unwrap();
    writeln!(f, "{}", json!({"stage": "promotion", "status": "promoted", "submission": "zed-old", "value": 2.0})).unwrap();
    let out = crate::paths::scratch("sub-missing");
    crate::feed::build(&root, &out, "https://x", "2026-12-05T00:00:00Z").unwrap();
    let z = std::fs::read_to_string(out.join("aiken-lms/s/zed-old.html")).unwrap();
    assert!(z.contains("<h1><bdi>zed-old</bdi></h1>"));
    for bad in ["NaN", "undefined", ">null<"] { assert!(!z.contains(bad), "{bad}"); }
    let a = std::fs::read_to_string(out.join("aiken-lms/s/alice-unrolled.html")).unwrap();
    assert!(a.contains("No patch file on main."));
    assert_eq!(check_links(&out), Vec::<String>::new());
}

#[test]
fn the_research_page_mounts_the_map() {
    let root = super::tests::research_fixture("research-page");     // existing helper, made pub(super)
    let out = root.parent().unwrap().join("out");
    crate::feed::build(&root, &out, "https://x", "t").unwrap();
    let p = std::fs::read_to_string(out.join("t/index.html")).unwrap();
    assert!(p.contains("id=\"research-app\"") && p.contains("assets/research.js"));
    assert!(!out.join("assets/app.js").exists());
}
```

The fixture's two-run decision entries have two runs each. alice-unrolled has three entries (pr, infra_failed, promoted), so three tables. A missing patch for a landed-and-promoted id prints `No patch file on main.` in `#diff`.

- [ ] **Step 2: Run** `cargo test -p cb a_submission_page the_research_page`. Expected: FAIL.
- [ ] **Step 3: Implement.** Make `research_fixture` `pub(super)` in `pages.rs` tests.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass, and `the_builders_challenges_still_generate` still passes for `coin-select`.
- [ ] **Step 5: By eye.** Open the builder's `coin-select/index.html` over a local server (`python3 -m http.server -d <out>`). The map draws, clicking a point opens its panel, and the console has no errors. Open `aiken-lms/s/alice-unrolled.html` in the fixture: the verdict is the first sentence after the heading.
- [ ] **Step 6: Commit** `site: submission pages; research map moved to research.js`.

---

### Task 11: Notes and diff viewer

**Files:**
- Create: `crates/cb/src/pages/diff.rs`
- Modify: `crates/cb/src/pages/submission.rs`

**Interfaces:**
- Produces:
  ```rust
  pub(crate) const MAX_RENDERED_LINES: usize = 4000;
  pub(crate) const MAX_LINE_CHARS: usize = 1000;
  /// A landed patch file: (notes, diff). Notes are the text between the header's blank line and the diff (patch::split).
  /// If split fails, notes are empty and the whole text is rendered as a diff.
  pub(crate) fn render_patch_file(text: &str) -> (Html, Html);
  /// A unified git diff: a file list (path, +n, −n, linked to #f<i>), then per file a <details open id="f<i>">
  /// with a sticky <summary> and a <pre class="diff"> of lines, each <span class="dl dl-add|dl-del|dl-hunk|dl-meta|dl-ctx">.
  pub(crate) fn render_diff(diff: &str) -> Html;
  pub(crate) fn render_notes(notes: &str) -> Html;   // <pre class="notes"> of visible(notes); "" → empty Html
  ```
- Every line goes through `html::visible`. A line longer than `MAX_LINE_CHARS` is cut and followed by `<span class="cut">… <n> more characters in the raw patch</span>`. After `MAX_RENDERED_LINES` lines, rendering stops with `<p class="cut">Showing the first 4000 lines. The rest is in the raw patch.</p>`. File paths come from `diff --git a/<p> b/<p>` lines and are shown with `visible`. The raw link is `Href::internal("diffs/<slug>/<key>.patch", 2)`.
- `#notes` "Notes from the author" comes before `#diff` "The change", with `Raw patch` linked.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn diffs_render_by_file_and_line() {
    let d = "diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1,2 +1,2 @@\n-aa\n+bb\n ctx\n";
    let h = render_diff(d);
    assert!(h.as_str().contains("<span class=\"dl dl-del\">-aa</span>"));
    assert!(h.as_str().contains("<span class=\"dl dl-add\">+bb</span>"));
    assert!(h.as_str().contains("program.flat.hex") && h.as_str().contains("+1") && h.as_str().contains("−1"));
    let long = format!("diff --git a/x b/x\n@@ -1 +1 @@\n+{}\n", "C".repeat(5000));
    assert!(render_diff(&long).as_str().contains("4001 more characters in the raw patch"));
    let many: String = std::iter::once("diff --git a/x b/x\n@@ -1 +1 @@\n".to_string())
        .chain((0..5000).map(|i| format!("+{i}\n"))).collect();
    assert!(render_diff(&many).as_str().contains("Showing the first 4000 lines."));
}

#[test]
fn the_hostile_submission_is_inert_on_every_page() {
    let (out, _) = fixture_site("hostile");
    for f in walk_html(&out) {
        let t = std::fs::read_to_string(&f).unwrap();
        let name = f.display().to_string();
        assert!(!t.contains("<img"), "{name}");
        assert!(!t.contains("<b>m</b>"), "{name}");
        assert!(!t.contains("<script>alert"), "{name}");
        assert!(!t.contains('\u{202E}') && !t.contains('\u{202C}'), "{name}: raw bidi control");
        assert!(!t.to_lowercase().contains("href=\"javascript") && !t.to_lowercase().contains("src=\"javascript"), "{name}");
        assert!(t.matches("<script").count() == t.matches("<script src=\"").count()
                + t.matches("<script id=\"site-data\" type=\"application/json\">").count(), "{name}: inline script");
    }
    let m = std::fs::read_to_string(out.join("aiken-lms/s/mallory-xss.html")).unwrap();
    assert!(m.contains("&lt;/pre&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(m.contains("<span class=\"inv\" title=\"U+202E\">U+202E</span>"));
    assert!(m.contains(&"B".repeat(1000)) && m.contains("2000 more characters in the raw patch"));
    assert!(m.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert_eq!(check_links(&out), Vec::<String>::new());
}
```

`LONG_TOKEN_LEN` (3000) is above `MAX_LINE_CHARS`, so the notes line is cut at 1000 characters. The hostile summary is a header field: Task 3 clips it to 200 characters, and CSS wraps what remains. Escaped text still contains the letters `onerror=alert`, so the test checks for `<img`, not for that substring.

- [ ] **Step 2: Run** `cargo test -p cb diffs_render the_hostile_submission`. Expected: FAIL.
- [ ] **Step 3: Implement** `diff.rs` and wire it into `submission.rs`, for patch pages (`landed_patch` text) and in-place pages (`diffs/<slug>/<commit>.patch` text, kept from `pages::challenge`'s `patches` vector).
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye.** In the fixture's `mallory-xss.html`, the notes show the script text literally, `U+202E` marks are visible where the overrides were, the 3000-character token does not widen the page, and the diff's `+// U+202E hidden` line is visibly marked.
- [ ] **Step 6: Commit** `site: notes and diff viewer`.

---

### Task 12: Enhancement scripts and their tests

**Files:**
- Create: `crates/cb/assets/site/lib.js`, `crates/cb/assets/site/enhance.js`, `crates/cb/assets/site/test/lib.test.js`
- Modify: `crates/cb/src/pages.rs` (embed and write `lib.js`, `enhance.js`), `crates/cb/src/pages/layout.rs` (every page loads `lib.js` and `enhance.js`), `.github/workflows/ci.yml` (`CB_REQUIRE_NODE: '1'` beside `CB_REQUIRE_VALGRIND` on the `cargo test` step)

**Interfaces:**
- `lib.js` is a UMD-style wrapper: `module.exports = CB` under Node, and `window.CB` in the browser. Pure functions, no DOM:
  ```js
  CB.relTime(iso, nowMs)          // "just now" (<90 s), "<n> min ago" (<90 min), "<n> h ago" (<36 h), "<n> days ago" (<45 d), else "YYYY-MM-DD"; "" for a bad date
  CB.parseFilter(hash)            // "#attempts?by=alice&status=bad" -> {by: "alice", status: "bad"}; anything else -> {by: "", status: ""}
  CB.filterHash(f)                // inverse; "" values omitted; "#attempts" when both empty
  CB.rowMatches(row, f)           // row {by, status}; empty filter fields match everything
  CB.legacyTarget(hash, slugs)    // "#ledger-cbor" -> "ledger-cbor/index.html" if slug listed, else null
  CB.safeGithubUrl(u)             // today's safeUrl: https://github.com/... only, else null
  CB.prsFor(state, slug)          // today's pullsFor, without the global
  ```
- `enhance.js` (on `DOMContentLoaded`): adds `js` to `<html>`; unhides `button.copy` and copies the text of `#<data-copy>` (Clipboard API, then a select-and-execCommand fallback), with the button reading `Copied` for 2 s; fills `<time datetime>` text with `relTime` and keeps the UTC text in `title`; builds the attempts filter (two `<select>`: Outcome and Author, with options from the rows' data attributes), toggles `hidden` on rows, keeps the hash in step, and announces `<n> of <m> attempts` in an `aria-live="polite"` element; adds the theme button (light, dark, system; stored in `localStorage["cb-theme"]`; sets `data-theme` on `<html>`); on the hub, sends `legacyTarget` hashes on with `location.replace`; on a challenge page, fetches `../state.json` (same origin, relative) and, if it lists open PRs for this slug, fills `#open-prs` with links through `safeGithubUrl` and titles through `textContent`.
- The Rust test `site_js_unit_tests` (in `pages.rs` tests) runs `node --test crates/cb/assets/site/test/` when `node` is on `PATH`. Without node it passes with a message, unless `CB_REQUIRE_NODE=1`, when it fails.

- [ ] **Step 1: Write the failing tests** in `test/lib.test.js` (`node:test`, `node:assert/strict`, `require("../lib.js")`):

```js
test("relTime", () => {
  const now = Date.parse("2026-12-05T00:00:00Z");
  assert.equal(CB.relTime("2026-12-04T23:59:30Z", now), "just now");
  assert.equal(CB.relTime("2026-12-04T23:00:00Z", now), "60 min ago");
  assert.equal(CB.relTime("2026-12-04T12:00:00Z", now), "12 h ago");
  assert.equal(CB.relTime("2026-12-01T00:00:00Z", now), "4 days ago");
  assert.equal(CB.relTime("2026-01-01T00:00:00Z", now), "2026-01-01");
  assert.equal(CB.relTime("nope", now), "");
});
test("filters round-trip and never throw", () => {
  assert.deepEqual(CB.parseFilter("#attempts?by=alice&status=bad"), { by: "alice", status: "bad" });
  assert.deepEqual(CB.parseFilter("#attempts?by=%E0%A4%A"), { by: "", status: "" });
  assert.equal(CB.filterHash({ by: "alice", status: "" }), "#attempts?by=alice");
  assert.equal(CB.rowMatches({ by: "bob", status: "bad" }, { by: "", status: "bad" }), true);
  assert.equal(CB.rowMatches({ by: "bob", status: "bad" }, { by: "alice", status: "" }), false);
});
test("links", () => {
  assert.equal(CB.legacyTarget("#ledger-cbor", ["ledger-cbor"]), "ledger-cbor/index.html");
  assert.equal(CB.legacyTarget("#../x", ["ledger-cbor"]), null);
  assert.equal(CB.safeGithubUrl("javascript:alert(1)"), null);
  assert.equal(CB.safeGithubUrl("https://github.com.evil.io/"), null);
  assert.equal(CB.safeGithubUrl("https://github.com/o/r/pull/1"), "https://github.com/o/r/pull/1");
  assert.deepEqual(CB.prsFor({ pulls: [{ number: 1, challenges: ["a"] }, { number: 2, challenges: ["b"] }] }, "a").map(p => p.number), [1]);
});
```

- [ ] **Step 2: Run** `node --test crates/cb/assets/site/test/`. Expected: FAIL (`lib.js` missing).
- [ ] **Step 3: Implement** `lib.js`, `enhance.js`, the Rust test and the `ci.yml` line.
- [ ] **Step 4: Run** `node --test crates/cb/assets/site/test/` and `CB_REQUIRE_NODE=1 cargo test -p cb site_js_unit_tests`. Expected: PASS.
- [ ] **Step 5: By eye** (fixture over `python3 -m http.server`): on `aiken-lms/index.html`, Copy commands then paste into a text editor gives the 8 lines exactly. The Author filter set to `bob` shows 2 rows and the hash becomes `#attempts?by=bob`. Reloading with that hash keeps the filter. The theme button cycles and persists across pages. `index.html#aiken-lms` lands on the challenge page. With JavaScript disabled (browser setting), every row shows, no Copy button appears, and times read in UTC.
- [ ] **Step 6: Commit** `site: enhancement scripts with node-tested pure functions`.

---

### Task 13: The visual system

**Files:**
- Modify: `crates/cb/assets/site/style.css` (rewritten), `crates/cb/src/pages.rs` (asset size test)

**Interfaces:**
- Tokens, under `:root` (light) and `@media (prefers-color-scheme: dark) { :root:not([data-theme=light]) {…} }` plus `:root[data-theme=dark] {…}`. Names and values are copied exactly from the design's "Colour": `--paper`, `--surface`, `--ink`, `--muted`, `--rule`, `--pass`, `--fail`, `--wait`, and `--accent`, whose default is `#0F6B7A`/`#5CC3D1` and which the page's inline style overrides.
- Type: `@font-face` Instrument Sans (`font-weight: 400 700; font-stretch: 75% 100%`). The scale is `--t-1: 0.8125rem; --t0: 1rem; --t1: 1.25rem; --t2: 1.5625rem; --t3: 1.953rem; --t4: 2.441rem; --t-bar: 3.8125rem` (2.5rem under 720 px). Numbers (`.num`, `.bar-value`, table cells with `class="n"`) use `font-stretch: 75%; font-weight: 650; font-variant-numeric: tabular-nums`. If, by eye, digits in the leaderboard don't align (Instrument Sans lacking `tnum`), set `.n { font-family: system-ui, sans-serif }` and say so in the commit message. Prose `max-width: 68ch`, `line-height: 1.55`. Monospace only on `pre`, `code`, `kbd`.
- Layout: an 8 px spacing scale (`--s1: .5rem` … `--s6: 4rem`), `main` at most `70rem`, left-aligned. The challenge top is a two-column grid (bar, then Enter box) at ≥ 1100 px, and one column below. Sections are separated by `border-top: 1px solid var(--rule)` and `--s5` space. No `box-shadow` anywhere. `border-radius: 4px` only on `button`, `pre`, `input` and `select`.
- Signature elements: `.ruler` (the SVG scale under the bar, with the accent marker for the bar and the area beyond it hatched with a `repeating-linear-gradient` in the accent at 12% alpha), and `.chain` (lineage: `ul.chain` with a 2 px `--rule` left rail, each `li` with a 10 px square node in `--surface`, a 2 px border coloured by outcome class, and the record's node filled with the accent).
- Outcome classes `.out-good|plain|wait|bad|warn|base` set colour on the glyph only, and the word stays `--ink`.
- Diff: `.dl-add { box-shadow: none; border-left: 3px solid var(--pass); background: color-mix(in srgb, var(--pass) 8%, transparent) }`, `.dl-del` the same with `--fail`, `.dl-hunk` muted. `pre.diff { overflow-x: auto }`; `details > summary` sticky at `top: 0`. `.inv` is an outlined chip in `--wait`.
- Untrusted text containers (`bdi`, `.notes`, `td`) get `overflow-wrap: anywhere`.
- Phone (< 720 px): `.chart-wide { display: none }`, `.chart-narrow { display: block }` (the reverse above); tables with `class="stack"` become blocks with `td::before { content: attr(data-label) }`.
- Motion: `.chart .rec-line` animates `stroke-dashoffset` once, 900 ms, only inside `@media (prefers-reduced-motion: no-preference)`.
- Focus: `:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px }`.
- Print: hide the header buttons and filters.

- [ ] **Step 1: Write the failing tests** (`pages.rs`):

```rust
#[test]
fn assets_stay_within_their_byte_budget() {
    assert!(STYLE.len() <= 24 * 1024, "style.css {}", STYLE.len());
    assert!(LIB.len() + ENHANCE.len() <= 16 * 1024, "lib+enhance {}", LIB.len() + ENHANCE.len());
    assert!(RESEARCH.len() <= 34 * 1024, "research.js {}", RESEARCH.len());
    assert!(!STYLE.contains("box-shadow:") || STYLE.matches("box-shadow: none").count() == STYLE.matches("box-shadow:").count());
    assert!(!STYLE.contains("http://") && !STYLE.contains("https://") && !STYLE.contains("@import"));
}

#[test]
fn every_text_colour_pair_meets_contrast() {
    // parse "--name: #rrggbb;" in the :root block and in the dark block of STYLE
    for (scheme, vars) in [("light", css_vars(STYLE, ":root {")), ("dark", css_vars(STYLE, ":root[data-theme=dark] {"))] {
        for fg in ["--ink", "--muted", "--pass", "--fail", "--wait", "--accent"] {
            for bg in ["--paper", "--surface"] {
                let r = super::config::contrast(&vars[fg], &vars[bg]).unwrap();
                assert!(r >= 4.5, "{scheme} {fg} on {bg}: {r:.2}");
            }
        }
    }
}
```

`css_vars(css: &str, block_start: &str) -> HashMap<String, String>` is a test helper in `pages.rs`: it reads the `--name: #rrggbb;` lines from the first block that starts with `block_start`, up to its closing `}`.

- [ ] **Step 2: Run** `cargo test -p cb assets_stay every_text_colour`. Expected: FAIL until `style.css` has the new tokens (and the old one's `box-shadow` and size are gone).
- [ ] **Step 3: Implement** `style.css`. The class names used by Tasks 6–12 are the contract. Grep the Rust sources for `class=\"` and style every one, leaving no unused rules.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye,** both schemes (the theme button), at 1280 px and at 375 px (devtools device mode), on the fixture hub, `aiken-lms/index.html`, `mallory-xss.html`, and the builder's `ledger-cbor` and `coin-select`. Check that the bar number is the largest thing on the challenge page, that the ruler and chain read as the only decorated elements, that no layout puts identical rounded boxes in a grid, and that no label is in capitals.
- [ ] **Step 6: Commit** `site: visual system`.

---

### Task 14: Accessibility and no-JS fallbacks

**Files:**
- Modify: `crates/cb/src/pages/layout.rs`, `hub.rs`, `challenge.rs`, `submission.rs`, `chart.rs` (fixes the tests find), `crates/cb/src/pages.rs` (tests)

**Interfaces:**
- Rules the tests enforce on every generated `.html` file:
  - exactly one `<h1>`, and heading levels never skip downward (h1 → h3 without h2 fails);
  - `<main id="main"` and the skip link to `#main`;
  - every `<table>` has a `<caption>` (visually hidden where the section heading already says it, with `class="vh"`), and every `<th>` has a `scope`;
  - every `<svg` has `role="img"` and a non-empty `aria-label`, or `aria-hidden="true"`;
  - every `<button` has text content or `aria-label`; buttons that need JS carry `hidden` in the HTML;
  - every `<select>` and `<input>` has a `<label for>`;
  - the outcome glyphs are `aria-hidden="true"` and always followed by a word;
  - `lang="en"` on `<html>`, and a `<title>` that names the page and then the site title (`alice-unrolled: aiken-lms: Cardano post-quantum challenges`);
  - no `tabindex` greater than 0; no `autofocus`;
  - `<noscript>` appears nowhere: the content is already there.
- CSS: `.vh` is the standard visually-hidden pattern; `@media (prefers-reduced-motion: reduce) { * { animation: none !important; transition: none !important; scroll-behavior: auto !important } }`.

- [ ] **Step 1: Write the failing test.**

```rust
#[test]
fn every_page_meets_the_structure_rules() {
    let (out, _) = fixture_site("a11y");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
    let out2 = crate::paths::scratch("a11y-builder");
    crate::feed::build(&root, &out2, "https://x", "2026-12-05T00:00:00Z").unwrap();
    let mut problems = Vec::new();
    for f in walk_html(&out).into_iter().chain(walk_html(&out2)) {
        if f.ends_with("404.html") { continue; }
        problems.extend(structure_problems(&std::fs::read_to_string(&f).unwrap()).into_iter()
            .map(|p| format!("{}: {p}", f.display())));
    }
    assert_eq!(problems, Vec::<String>::new());
    assert!(STYLE.contains("prefers-reduced-motion: reduce"));
}
```

`structure_problems(html: &str) -> Vec<String>` is a `#[cfg(test)]` checker in `layout.rs` that implements the rules above with string scanning. Give it its own small unit test with one passing and one failing snippet per rule.

- [ ] **Step 2: Run** `cargo test -p cb every_page_meets structure_problems`. Expected: FAIL, with a list.
- [ ] **Step 3: Fix** each problem at its source.
- [ ] **Step 4: Run** `cargo test`. Expected: all pass.
- [ ] **Step 5: By eye, keyboard only,** on the fixture `aiken-lms/index.html`: Tab from the top reaches the skip link first, then the theme button, then the breadcrumb, Copy commands, Copy agent prompt, the two filters, and each attempt link, in reading order, with a visible focus ring each time. In macOS VoiceOver (or any screen reader) the bar reads as "To set a record, greater than or equal to 1.3553, Fee ratio vs the reference, higher is better". With `prefers-reduced-motion` emulated in devtools, the chart line does not animate.
- [ ] **Step 6: Commit** `site: accessibility and no-JS structure checks`.

---

### Task 15: Docs

**Files:**
- Create: `docs/site.md`
- Modify: `crates/cb/src/pages.rs` (module doc comment), `crates/cb/src/feed.rs` (module doc: the site is multi-page), `.github/workflows/site.yml` (comment only: "PR titles and run names are data, rendered as text" stays true; add that `site.toml` at the repo root sets the identity)

**Interfaces:**
- `docs/site.md` sections: *What `cb feed` writes* (the file tree with each page's path); *`site.toml`* (every key, its limit and default, the fallback behaviour, the two example files: the builder's and `FIXTURE_SITE_TOML`); *`[[metrics]]` in `context.toml`* (keys, the `aiken-lms` table from Task 2, and the warning that a `cb` older than this change refuses the key); *What is public* (per surface, from the design's "Untrusted text" table, plus "never published: `verify_detail`, the reason after its category, `host_policy` in `challenges.json`"); *Agent briefs* (what `agent.md` contains and why it carries no submission text); *Previewing* (`cargo test -p cb write_fixture_site -- --ignored --nocapture`, then `python3 -m http.server -d <dir>`); *Testing the scripts* (`node --test crates/cb/assets/site/test/`, `CB_REQUIRE_NODE`).
- No edit to `README.md` or `docs/pipeline.md` (kit plan).

- [ ] **Step 1: Write the test:** `docs_name_every_site_toml_key`, which reads `docs/site.md` and asserts it contains each of `title`, `intro`, `repo`, `public_repo`, `accent`, `accent_dark`, `setup`, `[[upcoming]]`, `when`, `link` and `[[metrics]]`.
- [ ] **Step 2: Run** `cargo test -p cb docs_name_every`. Expected: FAIL.
- [ ] **Step 3: Write** the docs.
- [ ] **Step 4: Run** `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`. Expected: clean.
- [ ] **Step 5: Commit** `site: docs/site.md`.

---

### Task 16: Full by-eye pass

No new code unless a check fails, in which case fix it in the owning file, add a test where one can express it, and note it in the commit.

- [ ] **Step 1: Build both sites.**
  - Fixture: `CB_SITE_OUT=/tmp/site-fixture cargo test -p cb write_fixture_site -- --ignored --nocapture`.
  - Builder: `cargo run -q -p cb -- feed --root challenges --out /tmp/site-builder --base-url http://localhost:8001 --at 2026-12-05T00:00:00Z`.
  - Serve each one under a sub-path, to mimic Pages: `mkdir -p /tmp/pages && ln -sfn /tmp/site-fixture /tmp/pages/cardano-pq-challenges && python3 -m http.server 8001 -d /tmp/pages`. Open `http://localhost:8001/cardano-pq-challenges/index.html`, and the same for the builder site.
- [ ] **Step 2: Check each page below in four views:** light at 1280 px, dark at 1280 px, light at 375 px, dark at 375 px. Tick each line only when it holds in all four views.

| Page | Must be seen |
|---|---|
| Hub (fixture) | the title and intro; "How entering works" as 7 numbered steps; aiken-lms with `1.3418` as the largest number in its row and `≥ 1.3553` beside it; both upcoming rows saying "Not open yet"; the activity table with mallory's row escaped; no horizontal scroll at 375 px |
| Hub (builder) | ledger-cbor and coin-select listed; no link to github.com/Ryun1/auto-research-challenge-builder; footer data links work |
| `aiken-lms/index.html` | the bar first; the ruler with three record marks and the bar marker; the chart steps at 12-01/02/03, with the narrow chart at 375 px; the leaderboard with 3 rows; measured values with `yes`; the commands copy exactly; agent prompt copy; 16 attempt rows, filterable; the lineage chain 4 generations deep plus the "not in this record" group holding mallory; the judging steps and threat model bullets; no text overflowing its column |
| `aiken-lms/s/alice-unrolled.html` | heading, verdict sentence, the facts with PR #5 and the profile link, three run tables, notes, diff with `src/lms.ak` and the hex file listed and collapsible |
| `aiken-lms/s/mallory-xss.html` | every hostile string visible as literal text; `U+202E` chips; the 3000-char token wrapped or cut, never widening the page; nothing executes (devtools console empty) |
| `aiken-lms/s/bob-constant.html` | "Not on main: only the summary is public."; two PR tables |
| `aiken-lms/s/frank-w-batch.html` | "Landed; waiting for the two runs on main." |
| `ledger-cbor/index.html` | `1.607×` record, the bar in `×`, SUBMITTING steps, attempts with diff links to existing `diffs/…patch` files, an in-place submission page with its diff |
| `coin-select/index.html` | the map draws and responds; static submissions table present; with JS off, the table still lists every submission |
| `404.html` (visit `/cardano-pq-challenges/nope/deeper`) | styled page, link home works |
| `aiken-lms/agent.md` | the numbers, the commands and the links, and nothing a submission wrote |

- [ ] **Step 3: Cross-cutting checks.**
  - Devtools Network panel on each page: every request goes to `localhost:8001`, with no third-party origin.
  - JavaScript disabled: every page above still shows its essential content (the bar, the board, the attempts, the lineage, the submission facts, the notes and the diff).
  - Keyboard only through `aiken-lms/index.html`: reading order, a visible focus ring each time, no trap in the diff viewer.
  - `prefers-reduced-motion: reduce` emulated: no animation.
  - Zoom 200% at 1280 px: nothing clipped.
  - `curl -s http://localhost:8001/cardano-pq-challenges/aiken-lms/index.html | grep -c '1.3553'` is at least 1: the number is in the HTML, not drawn by script.
  - Sizes: `du -sh /tmp/site-fixture/assets` reports under 140 KB; `wc -c /tmp/site-fixture/aiken-lms/index.html` reports under 150 KB.
- [ ] **Step 4: Run** `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `node --test crates/cb/assets/site/test/`. Expected: clean.
- [ ] **Step 5: Commit** any fixes, as `site: by-eye pass fixes`, and report to the maintainer with screenshots of the hub and `aiken-lms` in both schemes at both widths. Do not push or open a PR without being told to.
