# cb patch mode and the aiken-lms spike: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Measure whether `aiken-lms` is viable, and give `cb` a patch-submission mode plus release binaries, so a separate public repo can run challenges on a pinned `cb`.

**Architecture:** A simple challenge opts in with `[submissions] mode = "patch"`. A submission is one `.patch` file; `cb` parses and applies it with its own strict code (one implementation decides both "is this allowed" and "what tree results"), materialises the result as the workspace's `candidate/` directory, and from there the existing score and record logic runs. The record is identified by submission id instead of by commit.

**Tech Stack:** Rust (the `cb` crate; dependencies stay `libc`, `clap`, `serde`, `serde_json`, `toml`), `git` and POSIX `diff` as external tools, GitHub Actions for the release. Spike: Aiken v1.1.21, the `uplc` crate, `hbs-lms`.

**Spec:** `docs/superpowers/specs/2026-12-04-cardano-pq-challenges-design.md` (sections 2, 3, 4, 6 "Spike first", 7). Issue #122 is the challenge contract.

**This is plan 1 of 2.** Plan 2 (the UPLC kit, the `cardano-pq-challenges` repo and its workflows, the `aiken-lms` challenge, dry run and launch) is written after Task 0, because the kit's evaluator, the generator and the challenge parameters come from the spike. Its outline is at the end.

## Global Constraints

- Work on a branch `patch-mode` cut from `origin/main`, in a worktree. The checkout's current branch `coin-select-multiasset` is PR #119 and must not receive these commits.
- Commit per task on that branch. Do not push, open a PR, push a tag or create a release without the maintainer saying so.
- No new crate dependencies in `cb`.
- Every existing challenge (`[paths]`, in-place) must parse, gate, score, record and render exactly as before. `cargo test` passes after every task.
- In patch mode the workspace directory holding the patched tree is always `candidate`. Verifier and bench scripts read `candidate/` in both modes. `main` never has a `candidate/` directory for a patch-mode challenge.
- The results stage name for the two-run decision stays `promotion` (the spec's "Accept" is the workflow's name, not a stage).
- Patch ids match `[a-z0-9][a-z0-9-]{2,62}`. File path: `challenges/<slug>/submissions/<id>.patch`.
- Only file mode `100644`. No renames, copies, binary patches, symlinks, gitlinks or mode changes.
- A patch always applies to the challenge's `baseline/` tree. `[submissions] base` accepts only `"baseline"`.
- Patch header text is untrusted wherever it is shown: pass it through `pipeline::md` in comments and never into a shell.
- Large jumps are promoted automatically; there is no held-for-review status.
- Run tests with `cargo test -p cb <name>`; the full suite with `cargo test`.

## Review Focus

Failure modes the spec implies that are most likely to bite a participant. Each has a test in the task named.

1. The scored file has no trailing newline, or CRLF endings (a hex file written by a tool): the patch applies byte-exactly and `cb patch` then `cb score --patch` round-trips. (Task 4, Task 9)
2. A rejected patch was removed from `main` and someone reuses its id: the gate refuses, because the id is in `results.jsonl`. (Task 5)
3. The current record is the baseline, or the record's own patch is being re-scored: `--against-record` still produces a paired ratio. (Task 6)
4. `program.flat.hex` is one 32 KB line, or the patch has a NUL or invalid UTF-8: the first parses and applies; the second is refused with a message, never a panic. (Task 3)
5. `cb patch` is run with build outputs lying in `work/<slug>/src/` (Aiken's `build/`): it fails with the size limit and names the largest files, instead of writing a patch the gate will refuse. (Task 9)

---

### Task 0: Spike `aiken-lms` (throwaway)

No tests, no review, nothing committed to the builder. Work in `/Users/ryan/auto-research/aiken-lms-spike/`. The deliverable is the filled-in table at the end of this file and a go/stop call.

**Files:**
- Create: `/Users/ryan/auto-research/aiken-lms-spike/` (an Aiken project `lms/`, a Rust crate `eval/`)
- Modify: this file, section "Spike results"

- [ ] **Step 1: Naive verifier in Aiken.** Port RFC 8554 Algorithm 4b (LM-OTS candidate key), Algorithm 6a (LMS) and the HSS wrapper for L ∈ {1, 2}, typecodes `LMS_SHA256_M32_H5`/`H10` and `LMOTS_SHA256_N32_W4`/`W8`, written for clarity. Interface per #122: `(pk, msg, sig) -> Int`, the global leaf index or −1. Check it with Aiken tests on RFC 8554 Appendix F test cases 1 and 2.
- [ ] **Step 2: Get a closed UPLC term.** Run `aiken export --module lms --name hss_verify` (confirm the command exists in v1.1.21; if not, wrap the function in a validator and extract it). Record the exact encoding of `compiledCode` (hex of a CBOR bytestring wrapping flat, or bare flat) and the script size in bytes.
- [ ] **Step 3: Rust evaluator.** A crate using `uplc` at the version Aiken v1.1.21 depends on: decode the hex, apply three bytestring constants, evaluate with the PlutusV3 cost model under a budget of 10× the transaction limit (100e9 steps, 165e6 mem), print `{result, cpu, mem}`. Take the cost model and prices from Koios `cli_protocol_params` and note the date.
- [ ] **Step 4: Generator.** Check whether the `hbs-lms` crate can do seeded HSS L=1 `H10/W4` keygen and sign at a chosen leaf index. If it cannot, write a minimal RFC 8554 signer in the spike crate. Verify 20 generated signatures with Cisco `hash-sigs` (or, if building it is impractical, with a second independent implementation, and say which).
- [ ] **Step 5: Measure the baseline.** 64 salted valid signatures (32 B messages plus random lengths to 1 KiB): `cpu_mean`, `cpu_max`, `mem_mean`, `mem_max`, fee at 0.0577 lovelace/mem + 0.0000721 lovelace/step, and whether `max` fits 10e9 steps and 16.5e6 mem.
- [ ] **Step 6: Cross-check the evaluator.** Run the baseline on 5 inputs through the Haskell `uplc evaluate --counting` (IntersectMBO/plutus, pinned tag). Budgets must match exactly. This needs the `uplc` executable: **ask the maintainer before downloading it**, stating file, source and size; do not build it from source without asking either.
- [ ] **Step 7: One optimised variant.** Apply one cheap optimisation from #122 (build the `I‖q` prefix once). Measure `fee_ratio` (baseline fee / variant fee) on 10 different seeds; record min, max and spread.
- [ ] **Step 8: Wall time and RAM** of verify plus score for 64 signatures on this laptop (`/usr/bin/time -l`).
- [x] **Step 9: Fill in "Spike results"** and report to the maintainer. (Done 2026-12-04; step 6 not run, see the table.)

**Stop and ask the maintainer** if: the baseline's max does not fit one transaction; step 6 mismatches and the Haskell binary is not usable as the ranked evaluator; or no generator can be made to agree with a second implementation.

---

### Task 1: `[submissions]` in the spec, and accessors

**Files:**
- Modify: `crates/cb/src/challenge.rs` (`Spec`, `validate`, tests)
- Modify: every reader of `spec.paths`: `crates/cb/src/pipeline.rs`, `preflight.rs:635,710-716`, `feed.rs:87-96,164`, `pages.rs:393,416-417`, `main.rs:419`

**Interfaces:**
- Produces:
  ```rust
  pub struct Submissions { pub mode: String, pub base: String, pub editable: Vec<String>,
                           pub max_patch_bytes: u64, pub max_tree_bytes: u64 }
  // Spec: `pub paths: Option<Paths>`, `pub submissions: Option<Submissions>`
  impl Spec {
      pub fn patch_mode(&self) -> Option<&Submissions>;
      /// In-place: the entries of [paths] editable. Patch: [submissions] editable (relative to base).
      pub fn editable(&self) -> &[String];
      /// In-place: the single [paths] editable entry without its trailing slash, or Err if there are several. Patch: "candidate".
      pub fn candidate_dir(&self) -> Result<&str, String>;
      /// In-place: paths.max_bytes. Patch: max_tree_bytes.
      pub fn max_tree_bytes(&self) -> u64;
  }
  ```

- [ ] **Step 1: Write failing tests** in `challenge.rs`:

```rust
const PATCH_SPEC: &str = r#"
[challenge]
slug = "toy"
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
"#;

#[test]
fn patch_mode_spec_parses() {
    let s = Spec::parse(PATCH_SPEC).unwrap();
    assert!(s.patch_mode().is_some());
    assert_eq!(s.candidate_dir().unwrap(), "candidate");
    assert_eq!(s.editable(), ["program.flat.hex", "src/"]);
    assert_eq!(s.max_tree_bytes(), 1048576);
}

#[test]
fn patch_mode_spec_refusals() {
    let bad = |from: &str, to: &str| Spec::parse(&PATCH_SPEC.replace(from, to)).unwrap_err();
    assert!(bad("mode = \"patch\"", "mode = \"dir\"").contains("mode"));
    assert!(bad("base = \"baseline\"", "base = \"verifier\"").contains("base"));
    assert!(bad("editable = [\"program.flat.hex\", \"src/\"]", "editable = [\"../x\"]").contains("editable"));
    assert!(bad("max_patch_bytes = 262144", "max_patch_bytes = 0").contains("max_patch_bytes"));
    let both = PATCH_SPEC.replace("[commands]", "[paths]\neditable = [\"candidate/\"]\nmax_bytes = 9\n[commands]");
    assert!(Spec::parse(&both).unwrap_err().contains("not both"));
    let neither = PATCH_SPEC.split("[submissions]").next().unwrap().to_string()
        + PATCH_SPEC.split("max_tree_bytes = 1048576").nth(1).unwrap();
    assert!(Spec::parse(&neither).unwrap_err().contains("[paths] or [submissions]"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb patch_mode_spec` — expect compile failure (`patch_mode` not found).
- [ ] **Step 3: Implement.** Make `paths` optional, add `Submissions` (`deny_unknown_fields`), the four accessors, and validation: exactly one of the two sections; `mode == "patch"`; `base == "baseline"`; `editable` non-empty and canonical; both byte limits > 0. The existing "protected judge paths" check applies only to `[paths]`. Replace every `spec.paths.…` read outside `challenge.rs` with an accessor, without changing behaviour for in-place challenges.
- [ ] **Step 4: Run** `cargo test` — all pass, including every pre-existing test.
- [ ] **Step 5: Commit** `cb: [submissions] patch-mode spec and accessors`.

---

### Task 2: Patch header and ids

**Files:**
- Create: `crates/cb/src/patch.rs`
- Modify: `crates/cb/src/main.rs` (`mod patch;`)

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, PartialEq)]
  pub struct Header { pub challenge: String, pub builds_on: String, pub summary: String,
                      pub model: Option<String>, pub harness: Option<String> }
  impl Header { pub fn json(&self) -> serde_json::Value; pub fn render(&self) -> String; }
  pub fn is_id(s: &str) -> bool;
  /// True if `id` starts with the lower-cased login followed by '-'.
  pub fn id_belongs_to(id: &str, login: &str) -> bool;
  /// Splits a patch file into header, notes and the diff text (from the first "diff --git " line).
  pub fn split(text: &str) -> Result<(Header, String, &str), Vec<String>>;
  ```
- Header format: `Key: value` lines, then one blank line, then free notes, then the diff. Keys, each at most once: `Challenge` (required), `Summary` (required, 1–120 chars), `Builds-on` (optional, default `baseline`; `baseline` or a valid id), `Model`, `Harness` (optional). Any other key is an error. Values are trimmed, 1–200 chars, no control characters. A file with no `diff --git ` line is an error. `Header::json` keys: `challenge`, `builds_on`, `summary`, `model`, `harness`. `render` writes the lines in the order Challenge, Builds-on, Model, Harness, Summary, then a blank line.

- [ ] **Step 1: Write failing tests** in `patch.rs`:

```rust
const OK: &str = "Challenge: toy\nBuilds-on: baseline\nModel: m1\nSummary: lower the answer\n\nnotes here\n\ndiff --git a/answer b/answer\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";

#[test]
fn header_round_trip() {
    let (h, notes, diff) = split(OK).unwrap();
    assert_eq!(h.challenge, "toy");
    assert_eq!(h.builds_on, "baseline");
    assert_eq!(h.model.as_deref(), Some("m1"));
    assert_eq!(h.harness, None);
    assert_eq!(notes.trim(), "notes here");
    assert!(diff.starts_with("diff --git a/answer b/answer\n"));
    assert_eq!(split(&(h.render() + diff)).unwrap().0, h);
}

#[test]
fn header_refusals() {
    let bad = |t: &str| split(t).unwrap_err().join("; ");
    assert!(bad(&OK.replace("Summary: lower the answer\n", "")).contains("Summary"));
    assert!(bad(&OK.replace("Model: m1", "Color: red")).contains("Color"));
    assert!(bad(&OK.replace("Model: m1", "Challenge: other")).contains("twice"));
    assert!(bad(&OK.replace("Builds-on: baseline", "Builds-on: ../x")).contains("Builds-on"));
    assert!(bad(&OK.replace("lower the answer", &"x".repeat(121))).contains("Summary"));
    assert!(bad(&OK.replace("m1", "a\u{7}b")).contains("control"));
    assert!(bad("Challenge: toy\nSummary: s\n\nno diff here\n").contains("diff"));
    assert!(bad(&OK.replace("Summary: lower the answer\n\n", "Summary: lower the answer\n")).contains("blank line"));
}

#[test]
fn ids() {
    assert!(is_id("ryun1-unrolled-chains"));
    for bad in ["ab", "-abc", "Abc-x", "a_b-c", "a/b", &"a".repeat(64)] { assert!(!is_id(bad), "{bad}"); }
    assert!(id_belongs_to("ryun1-fast", "Ryun1"));
    assert!(!id_belongs_to("ryun1fast", "ryun1"));
    assert!(!id_belongs_to("other-fast", "ryun1"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb patch::` — expect failure (module empty).
- [ ] **Step 3: Implement** the items in Interfaces.
- [ ] **Step 4: Run** `cargo test -p cb patch::` — pass.
- [ ] **Step 5: Commit** `cb: patch header and ids`.

---

### Task 3: Diff parser and the path rules

**Files:**
- Modify: `crates/cb/src/patch.rs`

**Interfaces:**
- Consumes: `split` (Task 2), `paths::is_canonical`, `paths::within`.
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq)] pub enum Kind { Add, Modify, Delete }
  #[derive(Debug)] pub struct Hunk { pub old_start: usize, pub lines: Vec<(char, Vec<u8>)> } // ' ', '+', '-'; bytes include the newline unless stripped by "\ No newline"
  #[derive(Debug)] pub struct FileChange { pub path: String, pub kind: Kind, pub hunks: Vec<Hunk> }
  #[derive(Debug)] pub struct Patch { pub header: Header, pub notes: String, pub files: Vec<FileChange> }
  /// Parses a whole patch file. Every problem found is reported, not just the first.
  pub fn parse(bytes: &[u8]) -> Result<Patch, Vec<String>>;
  /// Rule checks against a challenge: header names `slug`; every path is inside `editable`.
  pub fn check(p: &Patch, slug: &str, editable: &[String]) -> Vec<String>;
  ```
- Accepted per file section, in git's order: `diff --git a/<p> b/<p>` (both paths equal), optional `new file mode 100644` or `deleted file mode 100644`, optional `index <x>..<y>[ 100644]`, `--- a/<p>` or `--- /dev/null`, `+++ b/<p>` or `+++ /dev/null`, then one or more hunks `@@ -<s>[,<n>] +<s>[,<n>] @@…` whose body line counts match the header, with `\ No newline at end of file` allowed after a line. A section with no hunks is refused (so is an empty-file add).
- Refused, each with a message naming the path and the line number: any other extended header (`old mode`, `new mode`, `rename from`, `rename to`, `copy from`, `copy to`, `similarity index`, `dissimilarity index`), `GIT binary patch`, `Binary files`, any mode other than `100644`, a quoted path (starts with `"`), a non-canonical path, a path listed twice, hunks out of ascending order, input that is not UTF-8 or contains a NUL byte. No limit on line length.

- [ ] **Step 1: Write failing tests:**

```rust
fn with_diff(d: &str) -> Vec<u8> { format!("Challenge: toy\nSummary: s\n\n{d}").into_bytes() }
const MODIFY: &str = "diff --git a/answer b/answer\nindex 1..2 100644\n--- a/answer\n+++ b/answer\n@@ -1 +1 @@\n-50\n+40\n";
const ADD: &str = "diff --git a/src/new.ak b/src/new.ak\nnew file mode 100644\n--- /dev/null\n+++ b/src/new.ak\n@@ -0,0 +1,2 @@\n+a\n+b\n";
const DEL: &str = "diff --git a/src/old.ak b/src/old.ak\ndeleted file mode 100644\n--- a/src/old.ak\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";

#[test]
fn parses_add_modify_delete() {
    let p = parse(&with_diff(&format!("{MODIFY}{ADD}{DEL}"))).unwrap();
    let kinds: Vec<_> = p.files.iter().map(|f| (f.path.as_str(), f.kind)).collect();
    assert_eq!(kinds, [("answer", Kind::Modify), ("src/new.ak", Kind::Add), ("src/old.ak", Kind::Delete)]);
    assert!(check(&p, "toy", &["answer".into(), "src/".into()]).is_empty());
}

#[test]
fn hostile_diffs_are_refused() {
    let cases: &[(&str, String)] = &[
        ("rename", "diff --git a/answer b/answer2\nsimilarity index 100%\nrename from answer\nrename to answer2\n".into()),
        ("mode change", "diff --git a/answer b/answer\nold mode 100644\nnew mode 100755\n".into()),
        ("exec add", MODIFY.replace("index 1..2 100644", "new file mode 100755")),
        ("symlink", "diff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+../verifier/run\n\\ No newline at end of file\n".into()),
        ("binary", "diff --git a/answer b/answer\nGIT binary patch\nliteral 1\nIc${NkU\n".into()),
        ("dotdot", MODIFY.replace("answer", "../answer")),
        ("absolute", MODIFY.replace("a/answer", "a//etc/passwd").replace("b/answer", "b//etc/passwd")),
        ("quoted", MODIFY.replace("a/answer b/answer", "\"a/ans\\twer\" \"b/ans\\twer\"")),
        ("paths differ", MODIFY.replace("+++ b/answer", "+++ b/other")),
        ("twice", format!("{MODIFY}{MODIFY}")),
        ("count mismatch", MODIFY.replace("@@ -1 +1 @@", "@@ -1,3 +1 @@")),
        ("no hunks", "diff --git a/answer b/answer\nindex 1..2 100644\n".into()),
    ];
    for (name, d) in cases { assert!(parse(&with_diff(d)).is_err(), "{name} was accepted"); }
}

#[test]
fn check_enforces_slug_and_editable() {
    let p = parse(&with_diff(MODIFY)).unwrap();
    assert!(check(&p, "other", &["answer".into()]).iter().any(|e| e.contains("Challenge")));
    assert!(check(&p, "toy", &["src/".into()]).iter().any(|e| e.contains("answer")));
}

#[test] // Review Focus 4
fn long_lines_parse_and_bad_bytes_are_refused() {
    let hex = "ab".repeat(16_384);
    let d = format!("diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1 +1 @@\n-00\n+{hex}\n");
    assert_eq!(parse(&with_diff(&d)).unwrap().files[0].hunks[0].lines[1].1.len(), 32_769);
    let mut nul = with_diff(MODIFY); nul.push(0);
    assert!(parse(&nul).unwrap_err().join(" ").contains("NUL"));
    let mut bad = with_diff(MODIFY); bad.extend([0xff, 0xfe]);
    assert!(parse(&bad).unwrap_err().join(" ").contains("UTF-8"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb patch::` — the new tests fail.
- [ ] **Step 3: Implement** `parse` and `check` as specified. A hand-written line parser; no regex crate.
- [ ] **Step 4: Run** `cargo test -p cb patch::` — pass.
- [ ] **Step 5: Commit** `cb: strict patch parser`.

---

### Task 4: Applying a patch, tree identity, materialise

**Files:**
- Modify: `crates/cb/src/patch.rs`

**Interfaces:**
- Consumes: `Patch`, `check` (Task 3); `Spec::patch_mode`, `Spec::max_tree_bytes` (Task 1).
- Produces:
  ```rust
  /// Copies `base` to `out` (must not exist) and applies `p`. Exact: no fuzz, no offsets.
  pub fn apply(p: &Patch, base: &Path, out: &Path) -> Result<(), String>;
  /// Identity of a tree's contents: git blob id of each regular file, then the git blob id of the
  /// sorted "<blob> <path>\n" listing. Errors on a symlink or other non-regular entry.
  pub fn tree_id(dir: &Path) -> Result<String, String>;
  pub fn tree_bytes(dir: &Path) -> Result<u64, String>;
  /// parse + check + apply + size and symlink checks, for a challenge directory. `out` receives the patched tree.
  pub fn materialise(challenge_dir: &Path, spec: &Spec, bytes: &[u8], out: &Path) -> Result<Patch, Vec<String>>;
  ```
- Apply rules: Modify needs the file to exist in `base`; Add needs it absent; Delete needs it present and the hunks to remove every line. For each hunk, the context and removed lines must equal the file's bytes at `old_start` exactly (line endings included). Files are written mode `0644`; directories left empty are removed. `materialise` also refuses a patch file larger than `max_patch_bytes`, a patched tree larger than `max_tree_bytes`, and a patched tree whose `tree_id` equals the base's.

- [ ] **Step 1: Write failing tests** (helper `fn tree(files: &[(&str, &[u8])]) -> PathBuf` writing into `paths::scratch`):

```rust
#[test]
fn apply_modify_add_delete() {
    let base = tree(&[("answer", b"50\n"), ("src/old.ak", b"x\n")]);
    let p = parse(&with_diff(&format!("{MODIFY}{ADD}{DEL}"))).unwrap();
    let out = paths::scratch("applied");
    apply(&p, &base, &out).unwrap();
    assert_eq!(std::fs::read(out.join("answer")).unwrap(), b"40\n");
    assert_eq!(std::fs::read(out.join("src/new.ak")).unwrap(), b"a\nb\n");
    assert!(!out.join("src/old.ak").exists());
    assert_eq!(std::fs::read(base.join("answer")).unwrap(), b"50\n"); // base untouched
}

#[test]
fn apply_is_exact() {
    let base = tree(&[("answer", b"51\n")]);
    let p = parse(&with_diff(MODIFY)).unwrap(); // expects "50"
    assert!(apply(&p, &base, &paths::scratch("a")).unwrap_err().contains("answer"));
    let p = parse(&with_diff(&MODIFY.replace("a/answer", "a/nope").replace("b/answer", "b/nope"))).unwrap();
    assert!(apply(&p, &base, &paths::scratch("b")).is_err()); // modify of a missing file
}

#[test] // Review Focus 1
fn no_trailing_newline_and_crlf_are_byte_exact() {
    let base = tree(&[("program.flat.hex", b"00ff"), ("src/a.ak", b"one\r\ntwo\r\n")]);
    let d = "diff --git a/program.flat.hex b/program.flat.hex\n--- a/program.flat.hex\n+++ b/program.flat.hex\n@@ -1 +1 @@\n-00ff\n\\ No newline at end of file\n+11ee\n\\ No newline at end of file\n\
             diff --git a/src/a.ak b/src/a.ak\n--- a/src/a.ak\n+++ b/src/a.ak\n@@ -1,2 +1,2 @@\n one\r\n-two\r\n+2\r\n";
    let out = paths::scratch("nl");
    apply(&parse(&with_diff(d)).unwrap(), &base, &out).unwrap();
    assert_eq!(std::fs::read(out.join("program.flat.hex")).unwrap(), b"11ee");
    assert_eq!(std::fs::read(out.join("src/a.ak")).unwrap(), b"one\r\n2\r\n");
}

#[test]
fn tree_id_tracks_content_and_paths() {
    let a = tree(&[("x", b"1\n"), ("d/y", b"2\n")]);
    let b = tree(&[("d/y", b"2\n"), ("x", b"1\n")]);
    let c = tree(&[("x", b"1\n"), ("d/z", b"2\n")]);
    assert_eq!(tree_id(&a).unwrap(), tree_id(&b).unwrap());
    assert_ne!(tree_id(&a).unwrap(), tree_id(&c).unwrap());
}

#[test]
fn materialise_enforces_limits_and_change() {
    // challenge dir with baseline/answer = "50\n" and a patch-mode spec whose editable = ["answer"],
    // max_patch_bytes = 400, max_tree_bytes = 8
    let (dir, spec) = toy_challenge();
    assert!(materialise(&dir, &spec, &with_diff(MODIFY), &paths::scratch("m1")).is_ok());
    let big = with_diff(&MODIFY.replace("+40", "+123456789"));
    assert!(materialise(&dir, &spec, &big, &paths::scratch("m2")).unwrap_err().join(" ").contains("max_tree_bytes"));
    let long = [with_diff(MODIFY), vec![b'\n'; 400]].concat();
    assert!(materialise(&dir, &spec, &long, &paths::scratch("m3")).unwrap_err().join(" ").contains("max_patch_bytes"));
    let noop = with_diff(&MODIFY.replace("+40", "+50"));
    assert!(materialise(&dir, &spec, &noop, &paths::scratch("m4")).unwrap_err().join(" ").contains("baseline"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb patch::` — new tests fail.
- [ ] **Step 3: Implement.** `tree_id` uses `git hash-object --stdin-paths` then `git hash-object --stdin` through `pipeline::git`-style calls; `toy_challenge` is a `pub(crate)` test helper later tasks reuse.
- [ ] **Step 4: Run** `cargo test -p cb patch::` — pass.
- [ ] **Step 5: Commit** `cb: apply patches exactly; tree identity`.

---

### Task 5: The gate in patch mode

**Files:**
- Create: `crates/cb/src/patchgate.rs`
- Modify: `crates/cb/src/pipeline.rs` (`Gate`, `gate`), `crates/cb/src/main.rs` (`Gate` command: `--actor`)

**Interfaces:**
- Consumes: `patch::{materialise, is_id, id_belongs_to, tree_id, Header}`, `pipeline::{git, git_str, read_results}`.
- Produces:
  ```rust
  // pipeline.rs
  pub struct Gate { /* existing fields */ pub mode: Option<String>, pub patch_sha: Option<String>, pub tree: Option<String> }
  pub fn gate(repo: &Path, root: &str, base: &str, head: &str, out: &Path) -> Gate;          // unchanged signature, actor = None
  pub fn gate_as(repo: &Path, root: &str, base: &str, head: &str, out: &Path, actor: Option<&str>) -> Gate;
  // patchgate.rs
  pub fn check(g: &mut Gate, repo: &Path, root: &str, slug: &str, spec: &Spec, base: &str, head: &str, actor: Option<&str>, out: &Path);
  ```
- `Gate::json` gains `"mode"` (`"patch"` or `"inplace"`; null for research), `"patch_sha"`, `"tree"`. In patch mode `submission` is the id and `declaration` is `Header::json()`.
- On success the patched tree is written to `out/<root>/<slug>/candidate/`, so `Source::Submission(out)` works unchanged.
- CLI: `cb gate --base <b> --head <h> [--actor <login>] --out <dir> --json <file>`.
- Rules, in this order, all problems reported:
  1. `git diff --name-status -z --no-renames <merge-base> <head>` is exactly one entry, status `A`, path `<root>/<slug>/submissions/<id>.patch`. Message otherwise: `a submission adds exactly one file, <root>/<slug>/submissions/<id>.patch; this PR also changes: …`.
  2. Challenge status is `open`.
  3. `is_id(id)`; with `actor`, `id_belongs_to(id, actor)` (message names the required prefix).
  4. The id is unused: no entry in `results.jsonl` at the merge-base has `submission == id` with `stage == "promotion"`.
  5. The head tree entry is mode `100644` and at most `max_patch_bytes` (checked from `git ls-tree -l` before the blob is read).
  6. `patch::materialise` passes (header, paths, apply, tree size, differs from baseline).
  7. `Builds-on` is `baseline` or an id whose file exists under `submissions/` at the merge-base.
  8. The patched tree's `tree_id` differs from that of every patch landed at the merge-base (materialise each; a landed patch that fails to materialise is skipped with a warning on stderr).

- [ ] **Step 1: Write failing tests** in `patchgate.rs`. Test helpers, all `pub(crate)` in `patchgate::tests` because later tasks reuse them:
  - `patch_repo() -> PathBuf`: a git repo containing only `challenges/toy/`, an open patch-mode challenge: `direction = "minimise"`, `expr = "value"`, `min_improvement_bips = 0`, `baseline/answer` = `50\n`, editable `["answer"]`, `max_patch_bytes = 600`, `max_tree_bytes = 64`; `verifier/run` passes when the answer in `candidate/answer` is ≤ 100; `bench/run` reports `{"metrics": {"value": <answer>}}`; one landed patch `submissions/alice-first.patch` (answer 45); `results.jsonl` holds one `promotion`/`rejected` entry for `alice-gone`. Everything committed on `main`.
  - `repo_with_status(status)`: the same with another challenge status.
  - `pr(dir, files: &[(&str, &str)]) -> String` and `pr_owned(dir, &[(String, String)])`: write the files on a detached head from `main`, commit, return the sha. `pr_script(dir, script)`: the same from a shell script.
  - `P40`: the Task 2 `OK` patch (answer 50 → 40).

```rust
#[test]
fn gate_accepts_one_patch_and_exports_the_tree() {
    let dir = patch_repo();
    let h = pr(&dir, &[("challenges/toy/submissions/bob-lower.patch", P40)]);
    let out = paths::scratch("pg");
    let g = pipeline::gate_as(&dir, "challenges", "main", &h, &out, Some("Bob"));
    assert!(g.errors.is_empty(), "{:?}", g.errors);
    assert_eq!(g.mode.as_deref(), Some("patch"));
    assert_eq!(g.submission.as_deref(), Some("bob-lower"));
    assert_eq!(g.declaration.as_ref().unwrap()["summary"], "lower the answer");
    assert_eq!(std::fs::read(out.join("challenges/toy/candidate/answer")).unwrap(), b"40\n");
    assert_eq!(g.tree.as_deref().unwrap().len(), 40);
}

#[test]
fn gate_refusals_in_patch_mode() {
    let dir = patch_repo();
    let p = "challenges/toy/submissions";
    let cases: Vec<(&str, Vec<(String, String)>, &str)> = vec![
        ("second file", vec![(format!("{p}/bob-a.patch"), P40.into()), ("README.md".into(), "x".into())], "exactly one file"),
        ("judge edit", vec![("challenges/toy/verifier/run".into(), "exit 0".into())], "exactly one file"),
        ("modifies a landed patch", vec![(format!("{p}/alice-first.patch"), P40.into())], "exactly one file"),
        ("wrong extension", vec![(format!("{p}/bob-a.diff"), P40.into())], "exactly one file"),
        ("not the author's id", vec![(format!("{p}/carol-a.patch"), P40.into())], "bob-"),
        ("bad id", vec![(format!("{p}/Bob_A.patch"), P40.into())], "id"),
        ("id reused after rejection", vec![(format!("{p}/alice-gone.patch"), P40.into())], "already used"), // Review Focus 2 (actor alice)
        ("path outside editable", vec![(format!("{p}/bob-a.patch"), P40.replace("answer", "verifier"))], "editable"),
        ("duplicate tree", vec![(format!("{p}/bob-a.patch"), P40.replace("+40", "+45"))], "alice-first"),
        ("same as baseline", vec![(format!("{p}/bob-a.patch"), P40.replace("+40", "+50"))], "baseline"),
        ("unknown builds-on", vec![(format!("{p}/bob-a.patch"), P40.replace("Builds-on: baseline", "Builds-on: nobody-x"))], "Builds-on"),
        ("oversized patch", vec![(format!("{p}/bob-a.patch"), format!("{P40}{}", "\n".repeat(600)))], "max_patch_bytes"),
    ];
    for (name, files, needle) in cases {
        let actor = if name.starts_with("id reused") { "alice" } else { "bob" };
        let h = pr_owned(&dir, &files);
        let g = pipeline::gate_as(&dir, "challenges", "main", &h, &paths::scratch("pg"), Some(actor));
        assert!(g.errors.iter().any(|e| e.contains(needle)), "{name}: {:?}", g.errors);
    }
}

#[test]
fn gate_refuses_a_symlinked_patch_file_and_a_closed_challenge() {
    let dir = patch_repo();
    let h = pr_script(&dir, "ln -s ../verifier/run challenges/toy/submissions/bob-a.patch");
    assert!(!pipeline::gate_as(&dir, "challenges", "main", &h, &paths::scratch("pg"), Some("bob")).errors.is_empty());
    let dir = repo_with_status("draft");
    let h = pr(&dir, &[("challenges/toy/submissions/bob-a.patch", P40)]);
    assert!(pipeline::gate_as(&dir, "challenges", "main", &h, &paths::scratch("pg"), Some("bob")).errors.iter().any(|e| e.contains("not open")));
}

#[test]
fn an_id_prefix_shared_by_two_logins_is_accepted_for_either() {
    // "a-b-fast" passes for actor "a" and for actor "a-b"; authorship is recorded from the PR, not the name.
    let dir = patch_repo();
    let h = pr(&dir, &[("challenges/toy/submissions/a-b-fast.patch", P40)]);
    for actor in ["a", "a-b"] {
        assert!(pipeline::gate_as(&dir, "challenges", "main", &h, &paths::scratch("pg"), Some(actor)).errors.is_empty());
    }
}
```

- [ ] **Step 2: Run** `cargo test -p cb patchgate` — fail.
- [ ] **Step 3: Implement.** In `pipeline::gate_as`, after loading a simple `Spec`, branch to `patchgate::check` when `spec.patch_mode()` is some; the in-place path is untouched and sets `mode = "inplace"`.
- [ ] **Step 4: Run** `cargo test` — all pass.
- [ ] **Step 5: Commit** `cb: gate for patch submissions`.

---

### Task 6: Scoring a patch, and pairing against the record

**Files:**
- Modify: `crates/cb/src/pipeline.rs` (`Source`, `score`, `record_tree`), `crates/cb/src/main.rs` (`Score` command)

**Interfaces:**
- Consumes: `patch::materialise`, `Spec::candidate_dir`, `pipeline::current_record`.
- Produces:
  ```rust
  pub enum Source<'a> { AsIs, Baseline, Submission(&'a Path), /** A directory that is the candidate tree itself. */ Tree(&'a Path) }
  /// Materialises `<root>/<slug>/submissions/<id>.patch` (or a patch file at `path`) into a scratch dir.
  pub fn patched_tree(root: &Path, slug: &str, patch_file: &Path) -> Result<PathBuf, String>;
  /// Patch mode: (record's submission id or "baseline", its tree). In-place: unchanged (commit, tree).
  pub fn record_tree(root: &Path, slug: &str) -> Result<Option<(String, PathBuf)>, String>;
  ```
- `score` uses `spec.candidate_dir()` wherever it used the single editable path. `Source::Baseline` fills from `<challenge>/baseline` in both modes. `Source::AsIs` on a patch-mode challenge is an error: `patch mode: give --patch, --id, --baseline or --submission`.
- In patch mode the paired block is `{"submission": <record id>, "value": r, "ratio": c / r}` (no `commit` key).
- CLI: `cb score <slug> [--patch <file> | --id <id> | --baseline | --submission <dir>] [--against-record] [--sandbox] --out <file>`; `--patch` and `--id` are refused for in-place challenges.

- [ ] **Step 1: Write failing tests** in `pipeline.rs` tests, using `patchgate::tests::patch_repo()` (Task 5). Add `pub(crate)` helpers `record_baseline(root)` (two baseline scores, then `record` at stage `baseline`) and `promote(root, id)` (appends a `promoted` entry with that `submission`) beside the existing pipeline test helpers:

```rust
#[test]
fn score_a_patch_file_and_a_landed_id() {
    let dir = patch_repo(); let root = dir.join("challenges");
    let f = dir.join("p.patch"); std::fs::write(&f, P40).unwrap();
    let t = patched_tree(&root, "toy", &f).unwrap();
    let c = score(&root, "toy", Source::Tree(&t), false, None).unwrap();
    assert_eq!(c["status"], "valid"); assert_eq!(c["value"], 40.0);
    let t = patched_tree(&root, "toy", &root.join("toy/submissions/alice-first.patch")).unwrap();
    assert_eq!(score(&root, "toy", Source::Tree(&t), false, None).unwrap()["value"], 45.0);
    assert!(score(&root, "toy", Source::AsIs, false, None).unwrap_err().contains("patch mode"));
}

#[test] // Review Focus 3
fn pairing_works_when_the_record_is_the_baseline_or_the_candidate_itself() {
    let dir = patch_repo(); let root = dir.join("challenges");
    record_baseline(&root);                                   // results.jsonl: baseline, submission "baseline"
    let (id, tree) = record_tree(&root, "toy").unwrap().unwrap();
    assert_eq!(id, "baseline");
    let cand = patched_tree(&root, "toy", &root.join("toy/submissions/alice-first.patch")).unwrap();
    let c = score(&root, "toy", Source::Tree(&cand), false, Some((&id, &tree))).unwrap();
    assert_eq!(c["paired"]["submission"], "baseline");
    assert_eq!(c["paired"]["ratio"], 45.0 / 50.0);
    promote(&root, "alice-first");                            // helper: append a promoted entry
    let (id, tree) = record_tree(&root, "toy").unwrap().unwrap();
    assert_eq!(id, "alice-first");
    let c = score(&root, "toy", Source::Tree(&cand), false, Some((&id, &tree))).unwrap();
    assert_eq!(c["paired"]["ratio"], 1.0);
}
```

- [ ] **Step 2: Run** `cargo test -p cb score_a_patch pairing_works` — fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` — all pass.
- [ ] **Step 5: Commit** `cb: score patches; pair against the record by submission id`.

---

### Task 7: Recording patch attempts

**Files:**
- Modify: `crates/cb/src/pipeline.rs` (`Attempt`, `record`), `crates/cb/src/main.rs` (`Record` command)

**Interfaces:**
- Produces:
  ```rust
  pub struct Attempt<'a> { /* existing */ pub submission: Option<&'a str>, pub meta: Option<&'a Value> }
  /// The identity a record is compared by: `submission` if the entry has one, else `commit`.
  pub fn record_identity(entry: &Value) -> Option<&str>;
  ```
- Entry fields added when `submission` is set: `submission`, and from `meta` only these keys, strings cut to 200 chars: `builds_on`, `harness`, `summary`, `pr`, `by_id`, `patch_sha`, `tree`. `model` keeps its existing field.
- A `baseline`-stage entry on a patch-mode challenge gets `submission: "baseline"`.
- The stale check compares `paired.submission` with `record_identity(current record)` in patch mode.
- CLI additions to `cb record`: `--gate <gate.json>` (patch mode, `pr` stage: supplies `submission`, header fields, `patch_sha`, `tree`), `--id <id>` (patch mode, `promotion` stage), `--pr <n>`, `--by-id <n>`. With `--id`, the header is read from the patch file in the checkout, and `by`, `by_id`, `pr` default to those of the latest `pr`-stage entry with the same `submission` and `patch_sha`; with none, `by` is `unknown`.
- Patch-mode stdout: `{"entry": <entry>, "remove": <path or null>}`, where `remove` is `challenges/<slug>/submissions/<id>.patch` exactly when stage is `promotion` and status is `rejected`. In-place stdout is unchanged.

- [ ] **Step 1: Write failing tests.** Helpers: `claim_for(root, id)` scores a landed patch un-paired; `paired_runs(root, id)` returns two scores of it made with `--against-record` semantics; `paired_runs_for_answer(root, n)` does the same for a tree whose answer is `n`.

```rust
#[test]
fn patch_attempts_carry_their_identity_and_header() {
    let dir = patch_repo(); let root = dir.join("challenges"); record_baseline(&root);
    let meta = json!({"builds_on": "baseline", "summary": "lower", "harness": "h", "pr": 7, "by_id": 99,
                      "patch_sha": "abc", "tree": "def", "extra": "dropped"});
    let claim = claim_for(&root, "alice-first");               // one un-paired score claim
    let a = Attempt { stage: "pr", commit: "c1", by: "alice", model: "m", at: "t1", submission: Some("alice-first"), meta: Some(&meta) };
    let e = record(&root, "toy", &[claim], &a).unwrap();
    assert_eq!(e["status"], "valid_claim_better");
    assert_eq!(e["submission"], "alice-first");
    assert_eq!(e["summary"], "lower"); assert_eq!(e["pr"], 7);
    assert!(e.get("extra").is_none());
    assert_eq!(read_results(&root, "toy").unwrap()[0]["submission"], "baseline");
}

#[test]
fn promotion_decides_against_the_record_by_submission() {
    let dir = patch_repo(); let root = dir.join("challenges"); record_baseline(&root);
    let runs = paired_runs(&root, "alice-first");              // two claims paired against "baseline"
    let a = Attempt { stage: "promotion", commit: "c2", by: "alice", model: "", at: "t2", submission: Some("alice-first"), meta: None };
    assert_eq!(record(&root, "toy", &runs, &a).unwrap()["status"], "promoted");
    assert_eq!(record_identity(current_record(&read_results(&root, "toy").unwrap()).unwrap()), Some("alice-first"));
    // the same runs are now stale: they were paired against "baseline"
    let a2 = Attempt { submission: Some("bob-x"), ..a };
    assert_eq!(record(&root, "toy", &runs, &a2).unwrap()["status"], "infra_failed");
}

#[test]
fn a_large_jump_is_promoted_without_review() {
    let dir = patch_repo(); let root = dir.join("challenges"); record_baseline(&root);
    let runs = paired_runs_for_answer(&root, 10);              // 5x better than the baseline's 50
    let a = Attempt { stage: "promotion", commit: "c", by: "bob", model: "", at: "t", submission: Some("bob-big"), meta: None };
    assert_eq!(record(&root, "toy", &runs, &a).unwrap()["status"], "promoted");
}
```

- [ ] **Step 2: Run** `cargo test -p cb patch_attempts promotion_decides a_large_jump` — fail.
- [ ] **Step 3: Implement.** Existing `Attempt { … }` literals in `main.rs` and tests get `submission: None, meta: None`.
- [ ] **Step 4: Run** `cargo test` — all pass.
- [ ] **Step 5: Commit** `cb: record patch attempts by submission id`.

---

### Task 8: `cb pending`, the list the Accept drain works through

**Files:**
- Create: `crates/cb/src/pending.rs`
- Modify: `crates/cb/src/main.rs` (`Pending` command, `mod pending;`)

**Interfaces:**
- Consumes: `pipeline::{read_results, git}`.
- Produces:
  ```rust
  pub struct Pending { pub pending: Vec<String>, pub stuck: Vec<String> }
  pub fn pending(root: &Path, slug: &str) -> Result<Pending, String>;
  ```
- CLI: `cb pending <slug> [--root challenges]` prints `{"pending": [...], "stuck": [...]}`.
- Definitions: *landed* = `submissions/*.patch` files in the working tree, ordered by the commit that first added each (`git log --reverse --diff-filter=A --name-only`), ties by name; a file not yet committed sorts last. *Decided* = a `promotion`-stage entry for that id with status `promoted`, `valid_not_promoted` or `rejected`. *Stuck* = not decided and three or more `promotion`-stage `infra_failed` entries. `pending` = landed, not decided, not stuck.

- [ ] **Step 1: Write failing test:**

```rust
#[test]
fn pending_lists_undecided_patches_in_landing_order() {
    let dir = patch_repo(); let root = dir.join("challenges"); record_baseline(&root);
    land(&dir, "zed-early", 44); land(&dir, "bob-later", 43); land(&dir, "carl-stuck", 42); // one commit each, in this order
    let p = pending(&root, "toy").unwrap();
    assert_eq!(p.pending, ["alice-first", "zed-early", "bob-later", "carl-stuck"]);
    append(&root, json!({"stage": "promotion", "status": "valid_not_promoted", "submission": "zed-early"}));
    append(&root, json!({"stage": "pr", "status": "valid_claim_better", "submission": "bob-later"}));
    for _ in 0..3 { append(&root, json!({"stage": "promotion", "status": "infra_failed", "submission": "carl-stuck"})); }
    let p = pending(&root, "toy").unwrap();
    assert_eq!(p.pending, ["alice-first", "bob-later"]);
    assert_eq!(p.stuck, ["carl-stuck"]);
}
```

- [ ] **Step 2: Run** `cargo test -p cb pending_lists` — fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p cb pending` — pass.
- [ ] **Step 5: Commit** `cb pending: landed patches without a verdict`.

---

### Task 9: `cb work` and `cb patch` for participants

**Files:**
- Create: `crates/cb/src/workdir.rs`
- Modify: `crates/cb/src/patch.rs` (`write`), `crates/cb/src/main.rs` (`Work`, `Patch` commands)

**Interfaces:**
- Consumes: `patch::{Header, materialise, is_id}`, `pipeline::patched_tree`.
- Produces:
  ```rust
  // patch.rs: the text of a patch file turning `base` into `work`, restricted to `editable`.
  pub fn write(header: &Header, notes: &str, base: &Path, work: &Path, editable: &[String]) -> Result<String, String>;
  // workdir.rs
  pub fn work(root: &Path, slug: &str, from: Option<&str>, force: bool) -> Result<PathBuf, String>;
  pub struct PatchArgs<'a> { pub id: &'a str, pub summary: &'a str, pub builds_on: Option<&'a str>,
                             pub model: Option<&'a str>, pub harness: Option<&'a str>, pub notes: Option<&'a Path>, pub work: Option<&'a Path> }
  pub fn write_patch(root: &Path, slug: &str, a: &PatchArgs) -> Result<PathBuf, String>;
  ```
- `cb work <slug> [--from <id>] [--force]`: writes `<repo top>/work/<slug>/` (the directory beside `challenges/`), a copy of `baseline/`, or of baseline plus the landed patch `<id>`. Refuses a non-empty target without `--force`. Records the origin in `work/<slug>.from` (`baseline` or the id). Prints the path and a reminder that `work/` should be git-ignored.
- `cb patch <slug> --id <id> --summary <text> [--builds-on <id>] [--model <m>] [--harness <h>] [--notes <file>] [--work <dir>]`: writes `challenges/<slug>/submissions/<id>.patch`; `Builds-on` defaults to the content of `work/<slug>.from`. Refuses to overwrite an existing patch file. After writing, it runs `materialise` on the result and deletes the file again if that fails.
- `write` produces, per changed file in sorted path order, a section `diff --git a/<p> b/<p>`, `new file mode 100644` or `deleted file mode 100644` where needed, then the output of `diff -u -L <old> -L <new>` (labels `a/<p>`, `b/<p>` or `/dev/null`). Files outside `editable` that differ from the base are an error listing them. Non-UTF-8 files are an error.
- If the written file would exceed `max_patch_bytes`, the error lists the five largest files in the work tree with their sizes.

- [ ] **Step 1: Write failing tests** in `workdir.rs`. `none()` is a test helper returning a `PatchArgs` with empty `id` and `summary` and every option `None`; `patch_repo_with_src()` is `patch_repo()` with `baseline/src/a.ak` added and editable `["answer", "src/"]`:

```rust
#[test]
fn work_then_patch_round_trips() {
    let dir = patch_repo(); let root = dir.join("challenges");
    let w = work(&root, "toy", None, false).unwrap();
    assert_eq!(w, dir.join("work/toy"));
    assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"50\n");
    assert!(work(&root, "toy", None, false).is_err());                 // already there
    std::fs::write(w.join("answer"), "30").unwrap();                   // Review Focus 1: no trailing newline
    let f = write_patch(&root, "toy", &PatchArgs { id: "bob-thirty", summary: "thirty", ..none() }).unwrap();
    assert_eq!(f, root.join("toy/submissions/bob-thirty.patch"));
    let t = pipeline::patched_tree(&root, "toy", &f).unwrap();
    assert_eq!(std::fs::read(t.join("answer")).unwrap(), b"30");
    assert!(std::fs::read_to_string(&f).unwrap().starts_with("Challenge: toy\nBuilds-on: baseline\nSummary: thirty\n\n"));
    assert!(write_patch(&root, "toy", &PatchArgs { id: "bob-thirty", summary: "again", ..none() }).is_err()); // no overwrite
}

#[test]
fn work_from_a_landed_patch_sets_builds_on() {
    let dir = patch_repo(); let root = dir.join("challenges");
    let w = work(&root, "toy", Some("alice-first"), false).unwrap();
    assert_eq!(std::fs::read(w.join("answer")).unwrap(), b"45\n");
    std::fs::write(w.join("answer"), "44\n").unwrap();
    let f = write_patch(&root, "toy", &PatchArgs { id: "bob-on-alice", summary: "s", ..none() }).unwrap();
    assert!(std::fs::read_to_string(f).unwrap().contains("Builds-on: alice-first\n"));
}

#[test]
fn patch_refuses_changes_outside_editable_and_unchanged_trees() {
    let dir = patch_repo(); let root = dir.join("challenges");
    let w = work(&root, "toy", None, false).unwrap();
    assert!(write_patch(&root, "toy", &PatchArgs { id: "bob-none", summary: "s", ..none() }).unwrap_err().contains("baseline"));
    std::fs::write(w.join("stray.txt"), "x\n").unwrap();
    assert!(write_patch(&root, "toy", &PatchArgs { id: "bob-stray", summary: "s", ..none() }).unwrap_err().contains("stray.txt"));
    assert!(!root.join("toy/submissions/bob-stray.patch").exists());
}

#[test] // Review Focus 5
fn an_oversized_patch_names_the_largest_files() {
    let dir = patch_repo_with_src(); let root = dir.join("challenges");
    let w = work(&root, "toy", None, false).unwrap();
    std::fs::create_dir_all(w.join("src/build")).unwrap();
    std::fs::write(w.join("src/build/out.uplc"), "x\n".repeat(2000)).unwrap();
    let e = write_patch(&root, "toy", &PatchArgs { id: "bob-big", summary: "s", ..none() }).unwrap_err();
    assert!(e.contains("max_patch_bytes") && e.contains("src/build/out.uplc"), "{e}");
}
```

- [ ] **Step 2: Run** `cargo test -p cb workdir` — fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p cb workdir` — pass on macOS (BSD `diff`); note in the commit message that CI covers GNU `diff`.
- [ ] **Step 5: Commit** `cb work, cb patch: produce a submission locally`.

---

### Task 10: Preflight for patch-mode challenges

**Files:**
- Modify: `crates/cb/src/preflight.rs` (`broken_variants`, the editable lookup at :635, the size check at :710, the broken loop at :880)

**Interfaces:**
- Consumes: `Spec::{candidate_dir, max_tree_bytes, patch_mode}`, `patch::materialise`.
- Behaviour in patch mode: the broken variants are files `preflight/broken/<name>.patch` (`off-by-one`, `partial`, `constant` required; others sorted after). Each must pass `materialise` (a broken patch that the gate would refuse is itself a preflight failure: `broken/<name>.patch is not a valid submission: …`) and then fail verify. The baseline checks use `baseline/` as the candidate tree. The size check compares the baseline tree with `max_tree_bytes`. Report labels are unchanged (`broken: <name>`).

- [ ] **Step 1: Write failing tests** next to the existing preflight tests, on a patch-mode copy of their toy challenge (verifier passes only answer 42; baseline 42):

```rust
#[test]
fn preflight_runs_broken_patches() {
    let dir = patch_toy();                                  // three broken patches setting answer to 41, 4, 0
    let r = run_all(&dir);
    for name in ["off-by-one", "partial", "constant"] { assert_eq!(status(&r, &format!("broken: {name}")), Status::Pass); }
    assert!(r.checks.iter().all(|c| c.status != Status::Fail), "{:?}", r.checks); // baseline checks pass too
}

#[test]
fn a_broken_patch_that_passes_verify_or_is_not_a_valid_patch_fails_preflight() {
    let dir = patch_toy();
    write_broken(&dir, "constant", 42);                     // verifier accepts it
    assert_eq!(status(&run_all(&dir), "broken: constant"), Status::Fail);
    std::fs::write(dir.join("preflight/broken/partial.patch"), "not a patch").unwrap();
    let r = run_all(&dir);
    assert_eq!(status(&r, "broken: partial"), Status::Fail);
    assert!(detail(&r, "broken: partial").contains("not a valid submission"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb preflight_runs_broken a_broken_patch` — fail.
- [ ] **Step 3: Implement**, reusing the existing `workspace(dir, editable, sources, name)` with the materialised tree as the source.
- [ ] **Step 4: Run** `cargo test` — all pass.
- [ ] **Step 5: Commit** `cb preflight: broken variants as patches`.

---

### Task 11: Comment, feed and the "How to enter" panel

**Files:**
- Modify: `crates/cb/src/pipeline.rs` (`comment`), `crates/cb/src/feed.rs` (:87-96, :164), `crates/cb/src/pages.rs` (:372-420), `crates/cb/assets/site/app.js` (:504-511)

**Interfaces:**
- Comment, when `gate["mode"] == "patch"`: after the challenge line add ``Submission: `<id>` — <summary>`` (both through `md`). The footer becomes: `_This score is a claim from the PR run. A patch that verifies is landed on main and scored twice with fresh seeds; that decides the record._`
- Feed (`feeds/<slug>.json`): in patch mode the allowed-paths list is the single glob `<prefix>/submissions/*.patch` and `max_submission_bytes` is `max_patch_bytes`.
- Site JSON (`pages.rs`): add `"submission_mode": "patch" | "inplace"`, `"max_patch_bytes"` (patch mode only); `"editable"` and `"max_bytes"` come from the accessors. Each attempt and board row gains `submission`, `builds_on`, `harness`, `summary`, `pr` when the entry has them. For a patch-mode entry the downloadable diff is the landed patch file's text, published at `diffs/<slug>/<id>.patch`; if the file is no longer in the tree, `diff` is null.
- `app.js`: when `c.submission_mode === "patch"`, the lead reads: `Open a pull request from your fork that adds one file, ` + code `challenges/<slug>/submissions/<your-login>-<name>.patch` + `. CI scores it and comments the result on the PR.`

- [ ] **Step 1: Write failing tests:**

```rust
// pipeline.rs
#[test]
fn comment_for_a_patch_submission() {
    let gate = json!({"ok": true, "type": "simple", "mode": "patch", "slug": "toy", "submission": "bob-lower",
                      "declaration": {"summary": "lower <script>@everyone"}});
    let c = comment(&gate, Some(&json!({"status": "valid", "value": 40.0, "expr": "value"})), None);
    assert!(c.contains("Submission: `bob-lower`"));
    assert!(!c.contains("<script>") && !c.contains("@everyone"));
    assert!(c.contains("landed on main and scored twice"));
    assert!(!c.contains("On merge"));
}

// pages.rs, beside the existing challenge-json test
#[test]
fn patch_mode_challenge_json() {
    let dir = patch_repo_with_results();                    // baseline + alice-first promoted (pr 7, summary "lower")
    let c = challenge_for_test(&dir.join("challenges"), "toy");   // a test wrapper over `pages::challenge` with its other arguments defaulted
    assert_eq!(c["submission_mode"], "patch");
    assert_eq!(c["max_patch_bytes"], 600);
    let row = &c["attempts"].as_array().unwrap()[0];
    assert_eq!(row["submission"], "alice-first");
    assert_eq!(row["pr"], 7);
    assert_eq!(row["diff"], "diffs/toy/alice-first.patch");
}

// feed.rs
#[test]
fn patch_mode_feed_allows_only_patch_files() {
    let dir = patch_repo_with_results();
    let f = feed(&dir.join("challenges"), "toy", "https://x/feeds/toy.json", "t").unwrap();
    let text = f.to_string();
    assert!(text.contains("challenges/toy/submissions/*.patch"));
    assert!(!text.contains("candidate"));
}
```

- [ ] **Step 2: Run** `cargo test -p cb comment_for_a_patch patch_mode_challenge_json patch_mode_feed` — fail.
- [ ] **Step 3: Implement.** For the `app.js` change, build the site for the fixture with `cargo run -- feed --root <fixture>/challenges --out /tmp/site --base-url http://localhost --at 2026-12-04T00:00:00Z`, open `/tmp/site/index.html`, and confirm the lead sentence by eye in both modes (an in-place challenge from this repo, and the fixture).
- [ ] **Step 4: Run** `cargo test` — all pass.
- [ ] **Step 5: Commit** `cb: comment, feed and site for patch submissions`.

---

### Task 12: End-to-end test through the binary, and docs

**Files:**
- Create: `crates/cb/tests/patch_flow.rs`
- Modify: `docs/pipeline.md` (new section "Patch submissions"), `README.md` (command table: `cb work`, `cb patch`, `cb pending`, `cb score --patch`), `crates/cb/src/challenge.rs` (`submitting()` is unchanged; nothing scaffolds patch mode yet — that is the UPLC kit's job in plan 2)

**Interfaces:**
- Consumes: the `cb` binary (`env!("CARGO_BIN_EXE_cb")`), as `tests/research_measure.rs` does.

- [ ] **Step 1: Write the test.** One test, `patch_flow_from_work_to_record`, on a temp git repo that contains only `challenges/toy/` (no Cargo workspace, no `kits/`, no `candidates/`), running these commands and asserting on their JSON output:

  1. `cb score toy --baseline` twice, `cb record toy --stage baseline --run … --run …` → status `baseline`, `submission` `baseline`.
  2. `cb work toy`; write `40\n` to `work/toy/answer`; `cb patch toy --id bob-forty --summary forty`.
  3. Commit the patch on a branch; `cb gate --base main --head <sha> --actor bob --out sub --json gate.json` → `ok` true, `mode` `patch`.
  4. `cb score toy --submission sub --out score.json`; `cb record toy --stage pr --gate gate.json --run score.json --commit <sha> --by bob --pr 1 --at t` → `entry.status` `valid_claim_better`, `remove` null.
  5. Land it (commit the patch file on `main`); `cb pending toy` → `pending` is `["bob-forty"]`.
  6. `cb score toy --id bob-forty --against-record --out a.json` twice; `cb record toy --stage promotion --id bob-forty --run a.json --run b.json --commit <sha> --at t` → `entry.status` `promoted`, `entry.by` `bob`, `entry.pr` 1.
  7. `cb pending toy` → `pending` empty.
  8. A second patch setting the answer to 200 (verifier rejects above 100), landed and decided the same way → `entry.status` `rejected`, `remove` is `challenges/toy/submissions/bob-bad.patch`.
  9. `cb feed --root challenges --out site --base-url http://x --at t` succeeds and `site/feeds/toy.json` exists.
  10. `cb rank` and `cb site` in this repo exit non-zero with a message containing `candidates` (a clear error, not a panic: assert stderr has no `panicked`).

- [ ] **Step 2: Run** `cargo test -p cb --test patch_flow` — fix whatever the earlier tasks left inconsistent until it passes. If step 10 panics today, make those commands return an error.
- [ ] **Step 3: Write the docs.** `docs/pipeline.md` "Patch submissions": the file format, the eight gate rules, that patches apply to the frozen baseline, land-on-verify, the drain (`cb pending`), `remove` on rejection, and that fork PRs need the PR resolved through the API because `workflow_run.pull_requests` is empty for forks.
- [ ] **Step 4: Run** `cargo test` and `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` — clean.
- [ ] **Step 5: Commit** `cb: patch-mode end-to-end test and docs`.

---

### Task 13: Release binaries

**Files:**
- Create: `.github/workflows/release.yml`
- Modify: `crates/cb/Cargo.toml` (`version = "0.1.0"`), `Cargo.lock`, `crates/cb/src/main.rs` (make sure the clap command has `version`), `README.md` (a "Releases" paragraph)

**Interfaces:**
- Produces: on a pushed tag `cb-v<version>`, a GitHub Release with `cb-x86_64-unknown-linux-gnu`, `cb-aarch64-apple-darwin` and `SHA256SUMS` (the output of `sha256sum cb-*`). Plan 2's `scripts/get-cb.sh` and `cb.pin` consume exactly these names.
- Workflow shape: `on: push: tags: ['cb-v*']`; top-level `permissions: contents: read`. Job `build` (matrix `ubuntu-24.04` → `x86_64-unknown-linux-gnu`, `macos-15` → `aarch64-apple-darwin`): checkout, `rustup toolchain install`, a step that fails unless `cb-v$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | select(.name=="cb") | .version')` equals `$GITHUB_REF_NAME`, `cargo build --locked --release`, `cargo test --locked --release`, copy `target/release/cb` to `cb-<target>`, upload as an artifact. Job `publish` (`needs: build`, `permissions: contents: write`, `ubuntu-24.04`): download both artifacts, write `SHA256SUMS`, `gh release create "$GITHUB_REF_NAME" --verify-tag --title "$GITHUB_REF_NAME" --notes "cb $GITHUB_REF_NAME" cb-* SHA256SUMS`.
- Actions are pinned by the same commit SHAs the other workflows use (`actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1`, `actions/upload-artifact@043fb46d1a93c77aae656e7c1c64a875d1fc6a0a`, `actions/download-artifact@3e5f45b2cfb9172054b4087a40e8e0b5a5461e7c`).
- A tag push is a `push` event, already allowed by the repo's Actions event policy 23451; no policy change.

- [ ] **Step 1: Write the test** in `crates/cb/tests/patch_flow.rs`:

```rust
#[test]
fn version_flag_prints_the_crate_version() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cb")).arg("--version").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), concat!("cb ", env!("CARGO_PKG_VERSION")));
    assert_eq!(env!("CARGO_PKG_VERSION"), "0.1.0");
}
```

- [ ] **Step 2: Run** `cargo test -p cb --test patch_flow version_flag` — fail.
- [ ] **Step 3: Implement** the version bump and the workflow.
- [ ] **Step 4: Verify.** `cargo test` passes. Lint the workflow with `actionlint .github/workflows/release.yml` if `actionlint` is installed; otherwise parse it with `python3 -c "import yaml,sys; yaml.safe_load(open(sys.argv[1]))" .github/workflows/release.yml`.
- [ ] **Step 5: Commit** `cb 0.1.0: release workflow`.
- [ ] **Step 6: Hand over to the maintainer.** Report the branch and ask before pushing it or opening the PR. After the PR is merged, the maintainer (or Claude, when told to) pushes the tag `cb-v0.1.0`; check that the Release has the three files and that `sha256sum -c SHA256SUMS` passes on a downloaded binary.

---

## Spike results (filled in by Task 0)

| Question | Result |
|---|---|
| `aiken export` gives a closed term? Encoding of `compiledCode` | Yes (`aiken export --module lms --name hss_verify --trace-level silent`). Hex of one CBOR bytestring wrapping flat, UPLC 1.1.0. The term takes its arguments as Data (`unBData`), not raw bytestrings. |
| Baseline script size (bytes) | 1,852 flat (1,855 as CBOR) |
| Baseline `cpu_mean` / `cpu_max` | 3.383e9 / 3.879e9 |
| Baseline `mem_mean` / `mem_max` | 6.436e6 / 6.993e6 |
| Baseline fee per signature (ADA) | mean 0.615, max 0.683; about 60% from memory |
| Fits one transaction (10e9 steps, 16.5e6 mem)? Headroom | Yes: 38.8% of steps (2.58x), 42.4% of memory (2.36x) |
| `uplc` crate vs Haskell `uplc`: budgets identical? | Not run. Matching release plutus 1.37.0.0 has only `uplc-x86_64-linux-ghc96` (15.7 MB); first Apple Silicon build is 1.72.0.0. Both sides must be given the same cost-model parameters. Mainnet's PlutusV3 model has 350 entries; `uplc` 1.1.21 reads 297. |
| Generator: `hbs-lms` usable? Cross-checked against | Yes, seeded; a chosen leaf needs the counter overwritten in the private key bytes. Cisco `hash-sigs` accepted 20/20 and rejected 20/20 tampered; a Python RFC 8554 verifier agrees. |
| `fee_ratio` spread over 10 seeds (one variant) | 1.12544 to 1.12847 (27 bip range, 6.8 bip s.d.) for "build the I‖q prefix once" |
| Proposed `min_improvement_bips` | 100 |
| RFC 8554 Appendix F typecodes; ACVP LMS sigVer available? | Case 1: L=2, H5/W8 at both levels. Case 2: L=2, H10/W4 top, H5/W8 bottom. They cost 21.8–35.7e9 steps, so the verifier needs its 10x cap. ACVP has LMS sigVer only for M24/N24: not usable. |
| Verify + score wall time / peak RAM (laptop) | 16.4 s (13.9 s of it generating signatures) / 17 MB |
| Go or stop | **Go.** Correct on 768 salted signatures, both RFC cases and 137 tampered cases. Details and commands: `/Users/ryan/auto-research/aiken-lms-spike/RESULTS.md` |

## Plan 2 outline (written after Task 0)

1. **UPLC kit** in the builder (`kits/uplc/`, `cb new --kit uplc`): evaluator, cost model, differential mode, wrapper-fee harness, patch-mode `challenge.toml` template, broken patches. Then `cb-v0.2.0`.
2. **Maintainer steps**: create `Ryun1/cardano-pq-challenges`, Actions event policy, ruleset, `results` environment and deploy key, Pages from Actions — handed over as a script.
3. **Repo scaffold**: `LICENSE`, `CONTRIBUTING.md`, `cb.pin`, `scripts/get-cb.sh`, `.gitattributes` (union merge for `results.jsonl`), `.gitignore` (`work/`).
4. **Workflows**: Submission, Comment (PR resolved through the API; lands on verify), Accept (the drain, plus a daily schedule), Preflight, Site, CI.
5. **`aiken-lms`**: baseline and reference from the spike's verifier, generator, vectors, the six case classes, bench, example validator, broken patches, docs.
6. **Malicious-PR suite** for patch mode against the live repo, dry run from a second account, reset, baseline, open.
