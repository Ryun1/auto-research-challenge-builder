# `plutus-slh-dsa`: SLH-DSA-SHA2-128s verification in Plutus V3, from the kit to open: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add `plutus-slh-dsa` to `Ryun1/cardano-pq-challenges` as its second challenge and open it: a FIPS 205 SLH-DSA-SHA2-128s verifier as a Plutus V3 program, ranked by mainnet fee against a frozen naive baseline.

**Architecture:** The challenge is a copy of the UPLC kit from `cb` 0.2.0 with only its challenge-specific parts written: a generator over RustCrypto `slh-dsa` (`judge/harness/src/slh.rs`), the adapter that turns a seed into 135 verify cases, a 64-signature workload and 4 wrapper cases (`iface.rs`), an independent Python verifier with a model of wrong verifiers (`judge/crosscheck/`), official vectors as self-tests, the spike's Aiken program as baseline and reference, a stateless-lock wrapper, five broken patches, and the docs. The kit crate, the pipeline and `cb` do not change. Three repository scripts stop assuming one challenge. Launch reuses the existing workflows: Preflight on the runner, the baseline record, then `status = "open"`.

**Tech Stack:** `cb` 0.2.0 (pinned release binary); the kit's Rust judge (Rust 1.97.1, `uplc =1.1.24`) plus `slh-dsa =0.2.0`, `hmac 0.12`, `sha2 0.10` and `blake2 0.10` in the harness; Aiken v1.1.21 (maker's machine only); Python 3, stdlib only; OpenSSL ≥ 3.5 (maker's machine only); bash (macOS 3.2 and Ubuntu 5), jq, git, `gh`; GitHub Actions on `ubuntu-24.04`.

**Spec:** `docs/superpowers/specs/2026-12-05-plutus-slh-dsa-design.md` (builder repo). Binding inputs, read with it:
- the spike: `/Users/ryan/auto-research/plutus-slh-dsa-spike/` (`RESULTS.md`, `slh/lib/slh.ak`, `slh/lib/slh_tests.ak`, `slh/lib/slh_v1.ak`, `eval/slh/src/bin/gen.rs`, `py/slh_ref.py`, `py/acvp.py`, `xcheck.sh`, `out/baseline.flat.hex`, `out/v1.flat.hex`, `refs/acvp/`, `research/`);
- the shipped precedent: `challenges/aiken-lms/` and the repository scripts at `origin/main` of the public repo. Where the precedent plan (`/Users/ryan/auto-research/cardano-pq-challenges-admin/plan/2026-12-05-cardano-pq-challenges-repo.md`) and the shipped files differ, the shipped files win;
- the kit: `kits/uplc/` in the builder at tag `cb-v0.2.0`, and its README section "What to replace";
- issue #121, where this plan and the spec do not overrule it.

## Global Constraints

**Places**
- Work happens in a new worktree `/Users/ryan/auto-research/cardano-pq-challenges-slh`, branch `plutus-slh-dsa`, cut from `origin/main` of the public repo (Task 1 creates it). Never use `/Users/ryan/auto-research/cardano-pq-challenges` itself: its local `main` diverged from GitHub at launch. Paths in this plan are relative to the worktree root unless they start with `/`. `C` is `challenges/plutus-slh-dsa`; `J` is `C/judge`.
- Task 12 alone works in the builder repo, on its own branch and PR.
- The spike directory and `/Users/ryan/auto-research/cardano-pq-challenges-admin/` are read-only inputs, except that Task 10 saves one patch file and the measured timings in the admin directory. Nothing from either is committed to the public repo except the files a task names.

**`cb` and the kit**
- `cb` is the pinned 0.2.0 binary: `scripts/get-cb.sh`, then `export PATH="$PWD/.cb/bin:$PATH"`. Scripts call `"${CB_BIN:-cb}"`. No `cb` release and no `cb.pin` change is part of this plan.
- Unchanged from the scaffold: `J/kit/**`, `J/cost-model/**`, `J/rust-toolchain.toml`, `J/harness/src/bin/{verify,bench,wrapper-cases}.rs`, `C/verifier/run`, `C/bench/run`, `J/differential/{fetch-uplc.sh,uplc.pin,report.pl,probes/,divergence/}`. `J/harness/src/lib.rs` gains one line (`pub mod slh;`). `C/setup.sh` changes only its `BINS` line. Any other edit to a kit file is named in its task with the reason.
- Nothing under `challenges/aiken-lms/` changes: its judge is frozen by its recorded results.
- Once Task 11 records the baseline, `J/**`, `C/baseline/**`, `C/reference/**`, `C/verifier/**`, `C/bench/**` and `C/vectors/**` are frozen too.

**The judge**
- It never builds, executes or reads submission source. It reads `candidate/program.flat.hex` only. Aiken and OpenSSL run only on the maker's machine.
- The Haskell `uplc` executable is never downloaded to a developer's machine; the differential runs in CI only.
- Every entry point prints exactly one JSON object on stdout and diagnostics on stderr.
- After every task that touches `J`: `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked --release`, each with `--manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml`, are clean. These are "the judge checks". Tests that evaluate the baseline are run with `--release`: a debug build evaluates several times slower, and one baseline case is 45e9 steps.

**Values, verbatim from the spec**
- Contract: `λpk. λmsg. λsig. b`; arguments are Data `B` (32 B key, any-length message, 7,856 B signature); `b` is a V3 `bool` constant; pure mode, empty context, M′ = `0x00 ‖ 0x00 ‖ msg`.
- 135 verify cases: `salted` 16, `length` 3, `edge` 7, `shape` 6, `foreign` 4, `mutation` 67, `trap` 32, in that order. Workload 64. Wrapper cases 4.
- `min_improvement_bips = 250`. `max_patch_bytes = 262144`. `max_tree_bytes = 1048576`. Script cap 16,384 B (the kit's). Evaluation cap 100,000,000,000 steps and 165,000,000 mem (the kit's).
- `iface::TIME_LIMITS`: 90 s a case; 120 s + 4 s a case for a run.
- Baseline: 2,074 B of flat, sha256 `26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed`. On the seed-1000 workload: cpu_mean 44,790,228,271; cpu_max 48,331,636,986; mem_mean 76,010,554; mem_max 81,275,557; `fits_tx` false.
- Generator: `slh-dsa = "=0.2.0"`, `Sha2_128s`.

**Shell, Python, docs**
- Shell scripts run on macOS bash 3.2 and Ubuntu bash 5: no associative arrays, `mapfile`, `sed -i`, `readlink -f`, `stat -c` or `timeout`; hashes with `shasum -a 256`.
- Python is run as `python3 -I` and uses the standard library only.
- Public docs carry no private path, e-mail address, "Task n" or "Ruling n". Code blocks in `SUBMITTING.md` and `PROMPT.md` follow the shapes `scripts/test/docs.test.sh` requires.

**Git and GitHub**
- One commit per task on the branch. Commit and PR messages never contain `[skip actions]` or `[skip ci]`.
- Nothing is pushed, no PR is opened, no workflow is dispatched and nothing is merged without the maintainer saying so in that session, for that action. A push or merge that the session's permissions refuse is handed over as the exact command; it is not retried another way. Merges into `main` go through `gh pr merge <n> --squash --admin`.
- Issue comments and closing an issue are handed to the maintainer as a command with the text.

## Review Focus

1. **A program that returns its answer as Data** (`Constr 1 []`) or as an integer, as another toolchain's export may: verify must refuse it at `salted[0]` with a detail that names what it got, not accept it and not crash. Owner: Task 2, `a_data_encoded_bool_is_refused_with_a_readable_detail`.
2. **Leftovers of an Aiken build in the work tree** (`src/build/`, `src/aiken.lock`, `src/plutus.json`, `.DS_Store`): `cb patch` must not produce a patch the gate accepts with those inside, and the docs must say what to delete. Owner: Task 10, the round trip is run once with the leftovers present and once without.
3. **A correct program much heavier than the baseline** (near the evaluation cap on every case): it must get a verdict inside the time limits, not a time-limit kill that reads as a wrong answer. Owner: Task 2, the measurement step scales the baseline's time per case to the evaluation cap and compares 135 such cases with the run limit.
4. **An OpenSSL that cannot do SLH-DSA** (3.0 to 3.4, or LibreSSL as `openssl` on macOS): the local cross-check must refuse to run and say why; it must never print a pass. Owner: Task 1, `openssl-check.sh` run with `OPENSSL=/usr/bin/openssl`.
5. **A challenge with no cross-check file, or with two**: Preflight must say "skipped" for none and fail for two, never run the wrong challenge's reference. Owner: Task 8, the three new cases in `ci-scripts.test.sh`.

---

### Task 1: Worktree, scaffold, the generator `slh.rs`, official vectors, Python reference, OpenSSL check

**Files:**
- Create: `C/**` written by `cb new` (commit 1, verbatim)
- Create: `J/harness/src/slh.rs`, `J/harness/tests/slh_gen.rs`, `C/vectors/{official.json, extract.py, SOURCE.md}`, `J/crosscheck/slh_ref.py`, `J/crosscheck/openssl-check.sh` (mode 755)
- Modify: `J/harness/src/lib.rs` (one line `pub mod slh;`), `J/harness/Cargo.toml` (`[dependencies]` gains `slh-dsa = "=0.2.0"`, `hmac = "0.12"`, `sha2 = "0.10"`; `[dev-dependencies]` gains `hex = "0.4"`), `J/Cargo.toml` (after `[profile.release]`: `[profile.dev.package.slh-dsa]`, `[profile.dev.package.sha2]`, `[profile.dev.package.harness]`, each `opt-level = 3`, under a comment saying they are for `cargo test` without `--release` only), `J/Cargo.lock`

**Interfaces:**
- Consumes: the Global Constraints' places and `cb` 0.2.0.
- Produces: `harness::slh` as listed under "Names" at the end of this plan, plus `impl Key { pub fn sign_with_root(&self, msg: &[u8], pk_root: &[u8; N]) -> Vec<u8>; }`, deterministic pure signing by a `SigningKey::<Sha2_128s>::try_from(sk_seed ‖ sk_prf ‖ pk_seed ‖ pk_root)` (the crate checks only the length), so H_msg binds `pk_root` while the tree still reaches the real root; it asserts `verify(&[pk_seed, pk_root].concat(), msg, &sig)` is false. `Key` holds its three seeds and a `SigningKey<Sha2_128s>`. `sign` calls `try_sign_with_context(msg, &[], None)` (the crate then uses `PK.seed` as opt_rand: `raw_slh_sign_internal`, `opt_rand.unwrap_or(&pk_seed)`); `sign_internal` calls `slh_sign_internal(m_prime, None)`. `digest` computes R with `Hmac<sha2::Sha256>` and H_msg with `sha2::Sha256` by the formulas under "Names".
- `C/vectors/official.json`: `{"vectors": [{"name", "source", "pk", "sk", "msg", "sig", "valid"}, …]}`, six entries in the order under "Names", lowercase hex, `sk` the 64-byte ACVP key (`sk_seed ‖ sk_prf ‖ pk_seed ‖ pk_root`, the crate's `SigningKey::to_bytes` layout) or `null` for CIP-0206, `source` one line naming file and test id; written by `extract.py` with `json.dump(doc, f, indent=1)` and a final newline.
- `slh_ref.py --check FILE|-`: `{"cases": [{"id"?, "pk", "msg", "sig", "expect"}]}` hex, `expect` `true`, `false` or `"false|error"` (met by `false`; any exception is `false`); prints `{"ok", "n", "mismatches", "malformed", "malformed_ids"}` as `lms_ref.py` does; exit 0 all agree, 1 otherwise, 2 usage. `--digest FILE|-`: same input without `expect`; prints `{"digests": [<30-byte H_msg hex per case, R = sig[:16], M′ = 00 00 msg>]}`. No arguments: prints the result on the six official vectors.

- [ ] **Step 1: Worktree and scaffold.** Run `git -C /Users/ryan/auto-research/cardano-pq-challenges fetch origin && git -C /Users/ryan/auto-research/cardano-pq-challenges worktree add /Users/ryan/auto-research/cardano-pq-challenges-slh -b plutus-slh-dsa origin/main`; `cd` there; `scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"`; `cb --version` prints 0.2.0; `cb new --help` lists `uplc` for `--kit`. Run `cb new plutus-slh-dsa --family resource --kit uplc`, then `cb preflight plutus-slh-dsa --out target/preflight`. Expected: exit 0; in `target/preflight/plutus-slh-dsa.json`, `blocked` false, `broken: off-by-one`, `broken: partial`, `broken: constant` are `pass`, `kit placeholders` is `warn`. Preflight builds in a scratch copy, so then `(cd challenges/plutus-slh-dsa && ./setup.sh)`: `J/bin/` holds `uplc-judge`, `verify`, `bench`, `wrapper-cases`. Commit everything `cb new` wrote, unchanged: `plutus-slh-dsa: scaffold from the UPLC kit (cb 0.2.0), unchanged`.
- [ ] **Step 2: Fetch and vendor the vectors.** Into a temp dir, `curl -fsSL -o siggen.json https://raw.githubusercontent.com/usnistgov/ACVP-Server/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files/SLH-DSA-sigGen-FIPS205/internalProjection.json`, the same for `SLH-DSA-sigVer-FIPS205` into `sigver.json`, and CIP-0206's `test-vectors.json` at PR #1300's head (`gh pr view 1300 -R cardano-foundation/CIPs --json headRefOid,files`: the head must start `5e7cbd7e`; take the file's path from `files`) into `cip.json`. `shasum -a 256` must give `88ebee9d9aa95a38cd4ecf6c0bb63668782c3af9a931acbcd6364f86e6693347`, `fc63f0985992bad1e68d24a74b3eec2b82199b4a94b06ba7195b61c44ec092d0`, `3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d` (the copies the research used). **If any differs, stop and report.** Write `extract.py SIGGEN SIGVER CIP`: refuses a file whose sha256 is not its pin (exit 1); takes tcId 159 (group `deterministic: true`, no `additionalRandomness`) and 471 (`deterministic: false`) from sigGen, 266 (`testPassed: false`, reason `modified signature - SIGFORS`) from sigVer, and `verification` entries 9, 10, 11 (builtin `verifySlhDsaSignature`, expected true/false/false) from CIP, asserting the CIP key starts `01000401` and the signature `01000402` and stripping those 4 bytes (bodies 32 B and 7,856 B); writes `official.json` beside itself. Run it; record `shasum -a 256 C/vectors/official.json`. `SOURCE.md`: the ACVP commit and the two paths with their sha256, each case's group facts (tg19 deterministic external pure, tg55 hedged, tg19 sigVer), the census (84 SHA2-128s sigVer cases in six groups; tc266 is the only external, pure, empty-context one; the `-tr1` files have none; Wycheproof has no SLH-DSA), CIP-0206 PR #1300 head, path, sha256, entries 9 to 11 and the stripped headers, `official.json`'s sha256, the re-extract command, and that the source files are not kept and the vectors are judge self-tests, not verify cases.
- [ ] **Step 3: Write the failing tests** in `slh_gen.rs`:
  - `official_vectors_are_the_vendored_six`: names `["acvp-siggen-159", "acvp-siggen-471", "acvp-sigver-266", "cip0206-0", "cip0206-1", "cip0206-2"]`; msg lengths `[1143, 6704, 2176, 47, 47, 47]`; `valid` `[true, true, false, true, false, false]`; every pk 32 B, sig 7,856 B; `sk.is_some()` for the three ACVP ones; sha256 of `include_bytes!("../../../vectors/official.json")` equals the value recorded in Step 2.
  - `the_crate_gives_the_official_answers`: `slh::verify(&v.pk, &v.msg, &v.sig) == v.valid` for all six; `verify` is false for pk of 31 B and for sig of 7,855 B.
  - `tc159_is_reproduced_from_its_secret_key`: `let sk = v.sk.unwrap(); let k = Key::from_seeds(sk[0..16], sk[16..32], sk[32..48])`; `k.pk == sk[32..64] == v.pk`; `k.sign(&v.msg) == v.sig` (all 7,856 bytes).
  - `spike_cases_reproduce_gen_rs`: `spike_cases(1000, 64)`: `hex(pk) == "a10c424caeed842f9ed67035659573d768d79cec776a5f9aacd6fc755da2cef2"`; first six msg lengths `[32, 603, 32, 290, 32, 949]`; `sha256(cs[0].sig) == "3971abca431e408b779eb8ac8084b118c16e6f9c0e1cf7f9879adb6e4d50543c"`; every sig `SIG_LEN`; sha256 over all 64 of `u32 BE len(msg) ‖ msg ‖ sig` equals the value from Step 4 (computed from the spike's file, not from this generator).
  - `digest_indices_follow_fips205_bit_order`: `Digest{r: [0; 16], raw}` with `raw[i] = i`: `fors_indices()[..4] == [0, 258, 48, 1029]`, `idx_tree() == 0x0015_1617_1819_1a1b`, `idx_leaf() == 29`, `ht_leaves()[..2] == [29, 27]`, `!unused_bits_all_set()`; `raw = [0xff; 30]`: all 14 indices 4095, `idx_tree() == (1 << 54) - 1`, all seven leaves 511, `unused_bits_all_set()`; `raw = [0; 30]`: all zero, false.
  - `digest_predicts_the_signature`: key `Key::generate(&mut ChaCha20Rng::seed_from_u64(3))`, messages of 0, 1, 32 and 1,000 bytes: `digest(m).r == sign(m)[..16]`; `slh_ref.py --digest` on those four signatures returns each `hex(digest(m).raw)`.
  - `each_signing_mode_binds_its_m_prime`: for one key and 32 B message, `verify` is true for `sign` and `sign_hedged(m, &[7; 16])` (whose R differs from `sign`'s) and false for `sign_ctx(m, &[1])`, `sign_internal(&[m])` and, under `pk` and under `pk_seed ‖ root'`, `sign_with_root(m, &root')` with `root'` = the root with byte 8 xored by 1.
  - `the_python_reference_agrees_on_twenty_signatures_and_twenty_flips`: `spike_cases(7, 20)` expecting `true`, the same with `sig[(i * 389) % SIG_LEN] ^= 1` expecting `false` (xcheck.sh's flip): exit 0, `"ok": true`, `"n": 40`.
  - `the_python_reference_gives_the_official_answers`: the six vectors through `--check`: exit 0, `"n": 6`.
  - `#[ignore] write_openssl_inputs`: `ChaCha20Rng::seed_from_u64(7)`; for i in 0..20: 48 bytes (`sk_seed ‖ sk_prf ‖ pk_seed`), `Key::from_seeds`, a 32 B message if i is even else `next_u32() % 1025` B, `sign`; writes `{"cases": [{"sk", "pk", "msg", "sig"}]}` (sk = the 48 bytes ‖ `pk[16..32]`) to the path in `SLH_OPENSSL_OUT`.
- [ ] **Step 4: Run** `cargo test --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test slh_gen`. Expected: FAIL (`slh` missing). The 64-case value is `f068cde310895b41d420ac2037ef46edf4d444bf70930bfa9395879e29bacd93` (sha256 over, for each case of the spike's `data/seed1000.jsonl` in order, the message length as 4 big-endian bytes, the message, the signature).
- [ ] **Step 5: Implement** the Cargo edits, then `cargo check --manifest-path J/Cargo.toml -p harness` once without `--locked` to add the new packages; `git diff -U0 J/Cargo.lock | grep '^-version'` must print nothing (no existing package moved). The lock then holds two each of `sha2` (0.10.9, 0.11.3), `hmac` (0.12.1, 0.13.0), `digest` (0.10.7, 0.11.3) and `rand_core` (0.6.4, 0.10.1); the bare `[profile.dev.package.sha2]` applies to both `sha2` versions with no warning (checked in a scratch crate with `cargo build -v`: both built with `opt-level=3`), so no version-qualified spec is needed. Implement `slh.rs`. `slh_ref.py` starts from the spike's `py/slh_ref.py` (`slh_verify`, `slh_verify_internal_mp` unchanged), drops its JSONL `__main__` and gains the command line above, modelled on `lms_ref.py`'s `parse_case`/`check`/`main`. `openssl-check.sh` (bash, `set -euo pipefail`, local only): `OPENSSL=${OPENSSL:-openssl}`; exit 3 with `openssl-check.sh: <version> has no SLH-DSA-SHA2-128s (needs OpenSSL 3.5 or later)` unless `"$OPENSSL" list -signature-algorithms` mentions `SLH-DSA-SHA2-128s`; runs the ignored test with `SLH_OPENSSL_OUT` in a `mktemp -d` dir (`cargo test --locked --release --manifest-path "$J/Cargo.toml" -p harness --test slh_gen -- --ignored --exact write_openssl_inputs`), splits it with `python3 -I` into `pk$i.der` (`3030300b0609608648016503040314032100 ‖ pk`), `sk$i.der` (PKCS#8 `3052020100300b06096086480165030403140440 ‖ sk`), `m$i`, `s$i`, `bad$i` (`s` with byte `(i*389) % 7856` xored by 1); per case `"$OPENSSL" pkeyutl -verify -rawin -pubin -keyform DER -inkey pk$i.der -in m$i -sigfile s$i` must succeed, the same with `bad$i` must fail, and `"$OPENSSL" pkeyutl -sign -rawin -keyform DER -inkey sk$i.der -in m$i -out o$i -pkeyopt deterministic:1` then `cmp -s o$i s$i` must succeed; prints `{"openssl": "<version>", "accepted": "a/20", "rejected": "r/20", "identical": "d/20"}`; exit 0 when all three are 20/20, 1 otherwise, 2 on usage or a failed step.
- [ ] **Step 6: Run** the test file (PASS) and the judge checks. Run `J/crosscheck/openssl-check.sh` with OpenSSL ≥ 3.5 (`OPENSSL=/opt/homebrew/bin/openssl`): exit 0, 20/20 three times; record its line in the commit message. Run it once with `OPENSSL=/usr/bin/openssl` (LibreSSL on macOS): exit 3 and the "has no SLH-DSA-SHA2-128s" line, with no pass line printed. `shellcheck -S warning J/crosscheck/openssl-check.sh` is clean. `cb preflight plutus-slh-dsa` still exits 0 (the toy `iface.rs` is unchanged).
- [ ] **Step 7: Commit** `plutus-slh-dsa: SLH-DSA-SHA2-128s generator over slh-dsa 0.2.0, official vectors, Python and OpenSSL cross-checks`.

---

### Task 2: Baseline and reference, `build-program.sh` arguments, verify classes, workload, `cases`, time limits

**Files:**
- Create: `C/baseline/src/{aiken.toml, lib/slh.ak, lib/slh_tests.ak, README.md}` (`slh.ak`, `slh_tests.ak` byte copies of the spike's `slh/lib/`; `aiken.toml` as under "Names", `description = "The plutus-slh-dsa baseline: a plain FIPS 205 SLH-DSA-SHA2-128s verifier"`); `C/baseline/program.flat.hex`, `C/reference/program.flat.hex` (identical; lowercase, 80 columns, final newline); `J/harness/src/bin/cases.rs`; `J/harness/tests/slh_iface.rs`
- Modify: `J/harness/src/iface.rs` (replaces the toy), `J/harness/Cargo.toml` (`[[bin]] name = "cases"`), `C/setup.sh` (`BINS="uplc-judge verify bench wrapper-cases cases"`, nothing else), `scripts/dev/build-program.sh`, `J/harness/tests/judge_bounds.rs` (one line)
- Delete: `C/baseline/src/toy.uplc`, `J/harness/tests/toy.rs`. Keep `J/differential/**` until Task 6.

**Interfaces:**
- Consumes: Task 1's `slh`.
- Produces: `iface` as under "Names" (`CONTRACT`, `CLASSES`, `WORKLOAD_CLASS`, `WORKLOAD_CASES`, `TIME_LIMITS`, `SlhCase` with `to_case()`, `verify_slh_cases`, `workload_slh_cases`, `verify_cases`, `workload`), built in the order of spec section 2; in `trap`, `root{i}` is `pk` with byte `16+i` xored by a random non-zero byte and the signature `sign_with_root(msg, &root')`; `seed{i}` keeps `salted[0]`'s signature. `CONTRACT` = `"a valid SLH-DSA-SHA2-128s signature (FIPS 205, pure, empty context: M' = 00 00 msg) of msg under the 32-byte pk returns True; anything else of the right lengths returns False; a pk that is not 32 bytes or a sig that is not 7,856 bytes returns False or fails with an evaluation error"`. `SlhCase.what` names the case (`len=603`, `leaf0=511`, `fors_sk3 byte 9 ^ 0x10`, `root8 ^ 0x5a`). `cases --seed N --set verify|workload [--raw] [--classes a,b]` is `aiken-lms`'s `cases.rs` with `LmsCase` → `SlhCase`, and its `expect_json` mapping `Expect::Bool(b)` to `b` and `Expect::BoolOrError(false)` to `"false|error"` (the original knows only the integer forms and dies on anything else): ids `<class>.<i>`, raw `expect` `true`, `false` or `"false|error"`, exit 2 on usage. Until Task 4, `iface.rs` keeps the scaffold's `WRAPPER` and `wrapper_cases` unchanged: `bin/wrapper-cases.rs` and bench use them.
- `build-program.sh <dir> <out> [<slug> <module> <function>]`: exactly 2 or 5 arguments (else the usage line, exit 1); defaults `aiken-lms lms hss_verify`; slug must match `^[a-z0-9][a-z0-9-]{0,62}$`, module and function `^[a-z_][a-z0-9_]*$`; the judge is `challenges/<slug>/judge/bin/uplc-judge`. No test exists for it today; its check is Step 5's byte comparison plus `scripts/test/lint.sh`'s shellcheck.

- [ ] **Step 1: Write the failing tests** in `slh_iface.rs` (`BASE`, `REFERENCE` via `include_bytes!`; class starts `SALTED 0, LENGTH 16, EDGE 19, SHAPE 26, FOREIGN 32, MUTATION 36, TRAP 103, N 135`):
  - `baseline_is_the_spike_program`: flat 2,074 B, sha256 `26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed`; `REFERENCE == BASE`; lowercase, 80-column lines, one final newline.
  - `verify_cases_have_seven_classes_in_order`: counts in first-seen order `== CLASSES ==` `[("salted", 16), ("length", 3), ("edge", 7), ("shape", 6), ("foreign", 4), ("mutation", 67), ("trap", 32)]`; 135 cases; `verify_slh_cases(1) == verify_slh_cases(1)`; seeds 1 and 2 differ in `salted[0].msg`; expectations per class as under "Names"; even salted messages 32 B; `length` messages 0, 1, 4,096 B; `shape` (pk, sig) lengths `[(32, 7855), (32, 7857), (32, 0), (31, 7856), (33, 7856), (0, 7856)]`; `foreign` names `["context", "prehash", "internal", "wrong_key"]`; `mutation[i]` for i in 0..64 has `workload_slh_cases(seed)[i]`'s pk and msg and its sig with exactly one bit flipped, for i < 50 inside the byte range of the i-th region (`sig_off`); `mutation[64]` and `[65]` differ from `salted[0]` in one bit of `msg`; `mutation[66]` is `length[2]` with one `0x00` appended to `msg`; `trap` `root{i}` differs from `salted[0].pk` only at byte `16+i` and has another signature, `seed{i}` only at byte `i` with the same signature.
  - `edge_cases_have_their_digest_shapes`: a test helper computes `Digest` from `(pk, msg, sig)` by the H_msg formula under "Names" (`r = sig[..16]`); edge 0 to 6: `ht_leaves()[0] == 0`, `ht_leaves()[0] == 511`, `ht_leaves()[6] == 0`, `ht_leaves()[6] == 511`, `fors_indices()[0] == 0`, `fors_indices()[13] == 4095`, `unused_bits_all_set()`; seeds 1 and 2.
  - `every_expectation_agrees_with_the_python_reference`: `cases --seed S --set verify --raw | slh_ref.py --check -` for S 1 and 2: exit 0, `n` 135, `malformed` 0; `--set workload` at 1000: `n` 64.
  - `the_baseline_passes_every_class`: for seeds 1, 2, `verify(BASE, &verify_cases(seed), &mainnet().unwrap())["detail"] == "135 cases passed: salted 16, length 3, edge 7, shape 6, foreign 4, mutation 67, trap 32"` (format: `lib.rs` `verify_watched`).
  - `workload_1000_reproduces_the_spike`: `workload_slh_cases(1000)` is `spike_cases(1000, 64)` expecting `Bool(true)`; `bench(BASE, BASE, &workload(1000), …)["metrics"]`: `fee_ratio` 1.0, `script_bytes` 2074, `fits_tx` false, `|cpu_mean − 44_790_228_271| < 1`, `|mem_mean − 76_010_554| < 1`, `cpu_max` 48_331_636_986, `mem_max` 81_275_557.
  - `the_official_vectors_through_the_baseline`: the six `vectors()` as `Case { class: "official", args [B pk, B msg, B sig], expect: Bool(valid) }`: `verify` detail `"6 cases passed: official 6"`.
  - `cases_bin_prints_the_kit_format`: `--seed 1 --set verify`: 135 cases, ids `salted.0` … `trap.31`, three `{"bytes"}` args each; `--set workload`: 64; `--raw`: keys `id, pk, msg, sig, expect`, exactly 6 `"false|error"`; `--classes shape,trap`: 38; `--classes nope`: exit 2, stderr contains `CONTRACT`.
  - `a_data_encoded_bool_is_refused_with_a_readable_detail`: `(program 1.1.0 (lam a (lam b (lam c (con data (Constr 1 []))))))` and the same returning `(con integer 1)`, each through `verify` on `verify_cases(1)`: `ok` false, `detail` starts with `salted[0]: expected true, got ` and names the value it got; neither panics.
  - `the_time_limits_are_the_designs`: `TIME_LIMITS` is 90 s / 120 s / 4 s; `harness::verify_limits(&verify_cases(1)).total` is 660 s; `harness::bench_phase_limits(&workload(1)).total` is 376 s.
- [ ] **Step 2: Run** `cargo test --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test slh_iface`. Expected: FAIL (the toy iface).
- [ ] **Step 3: Build the baseline.** Generalise `build-program.sh`. Copy the Aiken sources and write `aiken.toml`; `cd C/baseline/src && aiken check`: 6 tests pass. Run `scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src challenges/plutus-slh-dsa/baseline/program.flat.hex plutus-slh-dsa slh slh_verify` (after `(cd C && ./setup.sh)`), copy to `reference/`, `rm -rf C/baseline/src/build`. **If the flat sha256 is not `26f3adb6…7eed`, stop and report; do not adjust.** Byte compatibility: copy `challenges/aiken-lms/baseline/src` to a temp dir, build it with the two-argument form, and `cmp` the result with `challenges/aiken-lms/baseline/program.flat.hex`; three arguments exit 1 with the usage line.
- [ ] **Step 4: Implement** `iface.rs`, `cases.rs`, the `[[bin]]`, `BINS`; delete `toy.rs` and `toy.uplc`. In `judge_bounds.rs` change only `assert!(took < Duration::from_secs(60), …)` to `300`, with the comment `// plutus-slh-dsa: bench first evaluates the reference on the whole 64-case workload, each case about half of the evaluation cap; 300 s leaves room for a slower runner.`
- [ ] **Step 5: Run** the tests with `--release` (PASS) and the judge checks. `cb preflight plutus-slh-dsa --out target/preflight` now exits non-zero (`blocked` true) with exactly `broken: off-by-one`, `broken: partial` and `broken: constant` failing, because the toy patches no longer apply; every other check passes. Task 5 replaces them; say so in the commit message. Measure: copy `C` to a temp dir with `candidate/program.flat.hex` = the baseline; `CB_SEED=1 /usr/bin/time -p ./verifier/run` and `CB_SEED=1000 /usr/bin/time -p ./bench/run`. Record both wall times in the `TIME_LIMITS` doc comment (with the limits: verify 660 s, each bench phase 376 s, wrapper phase 136 s) and in the commit message. **If verify takes more than 165 s (a quarter of 660 s) or bench more than 188 s (two phases of 94 s), stop and report; do not raise the limits.** Then the heaviest honest program, by scaling: bench evaluates the 64 cases once for the reference and once for the candidate, here the same program, so one valid case takes `t = bench wall seconds ÷ 128` at 44,790,228,271 steps, and a correct program at the evaluation cap takes `t_cap = t × 100e9 ÷ 44,790,228,271` a case. Record `135 × t_cap` beside the 660 s limit. **If it is over 660 s, stop and report:** a correct program near the cap would be killed by the clock. `cb preflight plutus-slh-dsa` still exits 0; the kit's three toy broken patches no longer apply to the new baseline, so their checks fail until Task 5: say so in the commit message.
- [ ] **Step 6: Commit** `plutus-slh-dsa: spike baseline as baseline and reference; seven verify classes; workload = gen.rs; cases bin; time limits`.

---

### Task 3: The mutant model `slh_mutants.py` and its eight-seed test

**Files:**
- Create: `J/crosscheck/slh_mutants.py`, `J/harness/tests/slh_mutants.rs`

**Interfaces:**
- Consumes: the `cases` bin and `CLASSES` (Task 2).
- `python3 -I -B slh_mutants.py [--workload WFILE...] FILE...`, as `lms_mutants.py`: each FILE is `cases --set verify --raw` for one seed and each WFILE the same seed's `--set workload --raw`, in the same order (output gains `"skipped": {NAME: {WFILE: [ids]}}`); the first file's first valid case is what `memorise` remembers; prints `{"model": {FILE: [ids the unmutated model gets wrong]}, "mutants": {NAME: {FILE: <id of the first case it gets wrong> | null}}}`; `"false|error"` is met by `False`, any exception counts as `False`. Stdlib only; imports nothing from `slh_ref.py` (its own FIPS 205 verifier with switches).
- The switches, and the class expected to catch each first ("or earlier" = an earlier valid case can catch it on some seeds):

  | Switch | Shortcut | First caught |
  |---|---|---|
  | `root_prefix8` / `root_prefix15` / `root_prefix1` | compares root bytes `[:8]` / `[:15]` / `[:1]` | `trap[8]` / `trap[15]` / `trap[1]` or earlier (one byte matches a random root 1 time in 256) |
  | `root_suffix8` | compares root bytes `[8:]` | `trap[0]` |
  | `skip_root` | keeps the length checks, never compares the root | `foreign[0]` |
  | `constant_true` | returns True | `shape[0]` |
  | `trailing_sig` | accepts sig ≥ 7,856 B, ignores the rest | `shape[1]` |
  | `no_sig_len` | no sig length check, reads each node as `sig[off:off+16]` (short reads short) | `shape[1]` |
  | `trailing_pk` / `no_pk_len` | pk ≥ 32 B accepted / no pk length check; both read PK.seed = `pk[0:16]` and PK.root = `pk[16:32]` and ignore further bytes (with `pk[16:]` they would meet the contract) | `shape[4]` |
  | `idx_tree_unmasked` / `idx_leaf_unmasked` | no `mod 2^54` / no `mod 2^9` | `salted`, `edge[6]` at the latest |
  | `top_leaf_8bit` | top-layer leaf masked with 255 | `salted`, `edge[3]` at the latest |
  | `keypair_table_no_511` / `keypair_table_no_0` | keypair word (WOTS, WOTS_PK, FORS, FORS_ROOTS) wrong for 511 / for 0 | first valid case with that leaf; `edge[1]` / `edge[0]` at the latest |
  | `fors_table_no_4095` / `fors_table_no_0` | FORS leaf address wrong for index 4095 / 0 in any tree | `edge[5]` / `edge[4]` at the latest |
  | `fors_w3_no_57343` / `fors_w3_no_0` | FORS address word wrong only at its global ends: tree 13 index 4095 / tree 0 index 0 | `edge[5]` / `edge[4]` |
  | `tree_address_32bit` | tree address encoded from its low 32 bits | `salted[0]` |
  | `also_internal` | also accepts M′ = msg | `foreign[2]` |
  | `also_prehash` | also accepts HashSLH-DSA-SHA-256 M′ | `foreign[1]` |
  | `no_prefix` | M′ = msg only | `salted[0]` |
  | `skip_checksum` | chains 32 to 34 not run | `salted[0]` |
  | `skip_fors_tree_13` | tree 13's root taken as its leaf | `salted[0]` |
  | `swap_merkle_level_4` | XMSS path order reversed at height 4 | `salted[0]` |
  | `stop_one_layer_early` | hypertree stops after 6 layers | `salted[0]` |
  | `fors_digits_lsb_first` | 12-bit indices read little-endian | `salted[0]` |
  | `also_context` | also accepts M′ built with context `0x01` | `foreign[0]` |
  | `bottom_leaf_8bit` | bottom-layer leaf masked with 255 | `salted`, `edge[1]` at the latest |
  | `msg_first_1024` / `msg_first_4096` | hashes only the first 1,024 / 4,096 message bytes | `length[2]` / `mutation[66]` |
  | `error_not_false` | fails with an evaluation error where it should return False (modelled as its own result, which meets only `"false\|error"`) | `foreign[0]` |
  | `csum_8bit` | checksum reduced mod 256 | `salted` (9 signatures in 10 have a checksum ≥ 256 at some layer) |
  | `leaf_1byte` | keypair word built from the leaf's low byte | `salted`, `edge[1]` at the latest |
  | `skip_if_pk0_lt_85` / `skip_if_msglen_odd` / `skip_if_msg0_lt_64` / `skip_if_r0_lt_64` | returns True without verifying when `pk[0] < 85` / the message length is odd / `msg[0] < 64` / `sig[0] < 64`; honest otherwise | the `mutation` twin of the first workload case it skips; see the rule below |
  | `memorise` | True only on the remembered case (no real program keeps state; a check of the harness) | `salted[0]` (`salted[1]` on the first file) |

  No switch is aimed at `mutation`: in SLH-DSA every signature byte feeds a hash the verifier needs, so a verifier that skips a region also fails valid signatures (`salted`); `mutation` stays as the evidence that every region is bound (spec section 2).

- [ ] **Step 1: Write the failing test** `every_shortcut_fails_a_case_on_every_seed` in `slh_mutants.rs`, modelled on `aiken-lms`'s in `lms_iface.rs`: write `cases --seed s --set verify --raw` for s in 1..=8 into `CARGO_TARGET_TMPDIR/slh-mutants/seed{s}.json` (spawned in parallel); run the model on all eight; `model` is `[]` for every file; the mutant names equal `const MUTANTS: [&str; 41]` (the table, sorted); every mutant not in `NOT_WRONG` (empty) and not a `skip_if_*` has a non-null id on every seed; each `skip_if_*` mutant, on every seed, either has a non-null id or skips no case of that seed's workload (the model is also given `cases --seed s --set workload --raw` and reports, per file, the ids it answered without verifying); print each mutant's first class per seed.
- [ ] **Step 2: Run** `cargo test --release --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test slh_mutants -- --nocapture`. Expected: FAIL (no `slh_mutants.py`).
- [ ] **Step 3: Implement** `slh_mutants.py`. Check the unmutated model alone first: `model` must be `[]` on all eight files.
- [ ] **Step 4: Run** the test with `--release`. Expected: PASS; compare the printed classes with the table and put any difference in the commit message. Record the test's wall time there too.
  - **If a switch survives on some seed**, never delete or weaken it. Add cases to the class that should catch it, appended at the end of that class and drawn from their own `ChaCha20Rng` stream (a new salt constant), so every earlier case keeps its bytes. Update `CLASSES` and everything that depends on it: `slh_iface.rs` (class starts, `N`, counts, the `detail` string), the `cases` test counts, `TIME_LIMITS` arithmetic in its doc comment, and Tasks 5 and 6's labels. Rerun from Step 4 and name each added case in the commit message.
  - **If a switch is provably equivalent to the contract** (it returns the contract's answer on every input), move it to `NOT_WRONG` with the proof as its reason, as `aiken-lms` did for `truncated_path`, and stop to have the maintainer confirm before committing.
- [ ] **Step 5: Commit** `plutus-slh-dsa: mutant model; every shortcut caught on seeds 1 to 8`.

---

### Task 4: The wrapper validator and `fidelity_wrapper_fee`

**Files:**
- Modify: `J/wrapper/wrapper.uplc`, `J/wrapper/wrapper.flat.hex` (replace the toy), `J/harness/src/iface.rs` (`lock_message`, `lock_spends`, `wrapper_cases`, `WRAPPER`, `WRAPPER_CASES`), `J/harness/Cargo.toml` (`blake2 = "0.10"`), `J/Cargo.lock`
- Create: `J/harness/tests/slh_wrapper.rs`

**Interfaces:**
- `wrapper.uplc`, a hand-written V3 spending validator `λf. λctx.`, its header comment modelled on `aiken-lms`'s (no `[KIT-TOY]`):
  1. `ctx = Constr 0 [txInfo, redeemer, scriptInfo]`; `scriptInfo` must be `Constr 1 [ownRef, Constr 0 [datum]]` (any other tag: `error`);
  2. `outputs` = field 2 of `txInfo` (a Data list);
  3. `msg = blake2b_256(serialiseData(listData [ownRef, outputs]))`;
  4. `b = f datum (bData msg) redeemer` (datum `B pk`, redeemer `B sig`, both passed as Data);
  5. `force (ifThenElse b (delay (con unit ())) (delay error))`. Any other failure is an error.
- Encoded with `J/bin/uplc-judge import J/wrapper/wrapper.uplc --out J/wrapper/wrapper.flat.hex`, as `aiken-lms`'s header says.
- `pub fn lock_message(own_ref: &PlutusData, outputs: &[PlutusData]) -> [u8; 32]` (callers pass `out_ref_data` / `tx_out_data`). `pub fn lock_spends(seed: u64) -> (Key, Vec<SpendContext>)`: RNG `seed ^ 0x5752_4150`, `Key::generate`, then per case k in 0..4 the tx id (32 B), `own_ref.tx_id` (32), the lock's script hash (28) and the payee's key hash (28); `own_ref.index` 0; one input `(own_ref, TxOut { Script(hash), 5_000_000, Inline(B pk) })`; outputs `[TxOut { PubKey(hash), 4_700_000, OutDatum::None }]`; fee 300_000; no signatories; `datum Some(B pk)`; `redeemer B sig`, `sig = key.sign(&lock_message(&out_ref_data(&own_ref), &[tx_out_data(&outputs[0])]))`. `wrapper_cases(seed)` = those contexts `.to_data()`.

- [ ] **Step 1: Write the failing tests** in `slh_wrapper.rs`:
  - `the_wrapper_text_is_its_flat_hex`: importing `wrapper.uplc` gives the committed hex; no `KIT-TOY`.
  - `the_cases_are_four_spends_drawn_as_documented`: 4 contexts with the fields above; `lock_spends(1) == lock_spends(1)`; `slh::verify(&key.pk, &msg, &sig)` for each.
  - `the_wrapper_accepts_every_signed_spend`: the baseline in the wrapper on `wrapper_cases(1)`: `Outcome::Unit` four times.
  - `the_wrapper_refuses_tampered_spends`: from case 0, each gives `Outcome::Error { budget_exceeded: false, .. }` with a code in `EVALUATION_ERROR_CODES`: (a) `outputs[0].lovelace + 1` after signing; (b) the redeemer replaced by a signature of the same message under `Key::generate(&mut ChaCha20Rng::seed_from_u64(99))`; (c) the redeemer with bit 0 of byte 100 flipped; (d) the datum replaced by that other key's pk. The untampered case 0 still gives `Unit`.
  - `bench_reports_the_wrapper_fee`: `bench_then_wrapper(BASE, BASE, &workload(1000), …, || wrapper_cases(1000))` metrics: `fee_ratio` 1.0, `script_bytes` 2074, no `fidelity_wrapper_error`; `fidelity_wrapper_fee` first asserted in (6_500_000, 9_000_000) lovelace, then pinned to the measured value within 1e-6, and `fidelity_wrapper_exec_fee` likewise.
  - `a_wrong_verifier_gets_an_error_not_a_fee`: `(program 1.1.0 (lam a (lam b (lam c (con bool False)))))` in the wrapper on `wrapper_cases(1)`: both fees `null`, `fidelity_wrapper_error` starts with `case 0:`.
- [ ] **Step 2: Run** `cargo test --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test slh_wrapper`. Expected: FAIL (the toy wrapper reads `I` data).
- [ ] **Step 3: Write** `wrapper.uplc`, encode it, add `blake2` (lock as in Task 1 Step 5), implement the three functions.
- [ ] **Step 4: Run** the tests with `--release` until they pass; replace the fee range with the exact values and rerun. Record the mean fee, cpu and mem of `wrapper_cases(1)` and the wrapper's flat size in the commit message (Task 7's docs quote them). Judge checks.
- [ ] **Step 5: Commit** `plutus-slh-dsa: stateless-lock V3 wrapper and fidelity_wrapper_fee`.

---

### Task 5: Five broken patches and `slh_broken.rs`

**Files:**
- Delete: `C/preflight/broken/{off-by-one,partial,constant}.patch` (the toy's)
- Create: `C/preflight/broken/{off-by-one,partial,constant,no-length-check,leaf-table-short}.patch`, `J/harness/tests/slh_broken.rs`

**Interfaces:**
- Each patch changes `src/lib/slh.ak` and `program.flat.hex`. Made with: `cb work plutus-slh-dsa --force`; edit `work/plutus-slh-dsa/src/lib/slh.ak`; `scripts/dev/build-program.sh work/plutus-slh-dsa/src work/plutus-slh-dsa/program.flat.hex plutus-slh-dsa slh slh_verify`; `rm -rf work/plutus-slh-dsa/src/build work/plutus-slh-dsa/src/aiken.lock work/plutus-slh-dsa/src/plutus.json`; `cb patch plutus-slh-dsa --id ryun1-broken-<name> --summary "broken: <what>"` (its "The patch carries" list names only those two files); `mv C/submissions/ryun1-broken-<name>.patch C/preflight/broken/<name>.patch`. Nothing is committed under `submissions/`.
- The changes (line numbers of the spike's `slh.ak`, sha256 `8eb37c5b…5417`) and the `detail` verify must print:

  | name | change | `detail` |
  |---|---|---|
  | `off-by-one` | `ht_layers`, line 315: `if j == layers_d {` → `if j == layers_d - 1 {` | `salted[0]: expected true, got false` |
  | `partial` | `ht_verify`, line 304: `ht_layers(1, sig_ht, seed, idx_tree, node, adrs) == root` → `slice(ht_layers(1, sig_ht, seed, idx_tree, node, adrs), 0, 8) == slice(root, 0, 8)` | `trap[8]: expected false, got true` |
  | `constant` | `slh_verify`, lines 401 to 408: parameters renamed `_pk`, `_msg`, `_sig`, body `True` | `shape[0]: expected false or an error, got true` |
  | `no-length-check` | `slh_verify_internal` lines 364 to 366 and 397, and `slh_verify` lines 402 to 404 and 407: the two `if length(…) != … { False } else { … }` reduced to their `else` bodies | `shape[1]: expected false or an error, got true` |
  | `leaf-table-short` | `compressed`, line 139: `to_byte(adrs.w1, 4)` → `keypair_word(adrs.w1)`; add after `padded_seed`: `/// Keypair address words 0 to 510, 4 bytes each, big-endian.` `const keypair_words: ByteArray = #"<hex>"` with `<hex>` the output of `python3 -I -c 'print("".join("%08x" % i for i in range(511)))'` (4,088 digits), and `fn keypair_word(i: Int) -> ByteArray { slice(keypair_words, 4 * i, 4) }`. For 511 the slice is empty, the address 18 bytes, the hash wrong | `<L>: expected true, got false` |

  `<L>` is the label of the first case in order among `salted`, `length`, `edge` whose digest has 511 among `ht_leaves()`; `edge[1]` guarantees one. `constant` passes `salted` to `foreign` (no length check fails before `shape`). `no-length-check` returns false on `shape[0]` (the last path node reads 15 bytes), true on `shape[1]`.

- [ ] **Step 1: Write the failing test** `slh_broken.rs`, from `aiken-lms`'s `lms_broken.rs`: the same exact-hunk `apply` helper and its self-test; for each patch, it holds `diff --git a/src/lib/slh.ak b/src/lib/slh.ak` and `Summary: broken: `; the patched `program.flat.hex` differs from `BASE`; for seeds 1 and 2, `verify(…, &iface::verify_cases(seed), …)` is `ok: false` with `detail` equal to the table's (for `leaf-table-short`, `<L>` computed in the test with Task 2's digest helper from the cases themselves).
- [ ] **Step 2: Run** `cargo test --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test slh_broken`. Expected: FAIL (the toy's patches do not apply to the baseline).
- [ ] **Step 3: Make** the five patches; delete the toy's three. `leaf-table-short`'s program stays under the 16,384 B cap (about 4.1 KB).
- [ ] **Step 4: Run** the test with `--release` (PASS) and the judge checks. `cb preflight plutus-slh-dsa --out target/preflight`: exit 0, the five `broken: <name>` checks `pass`.
- [ ] **Step 5: Commit** `plutus-slh-dsa: five broken patches, each refused where the classes say`.

---

### Task 6: Differential files and `differential_files.rs`

**Files:**
- Delete: `J/differential/programs/{base,constant,fast,lut,off-by-one,partial}.flat.hex`
- Create: `J/differential/programs/{baseline,off-by-one,partial,constant,no-length-check,leaf-table-short}.flat.hex`, `J/harness/tests/differential_files.rs`
- Modify: `J/differential/toy-cases.json`, `J/differential/run-ci.sh` (comments and `echo` lines only), `J/differential/sample/base-case-{a,e}.uplc` (first comment line only)

**Interfaces:**
- `programs/baseline.flat.hex` = `C/baseline/program.flat.hex`; each other one = its patch's `program.flat.hex` (apply the patch to the baseline as Task 5's test does).
- `toy-cases.json` = `{"cases": [...]}` with five cases of `cases --seed 1 --set verify`, byte for byte: `salted.0` (valid), `length.0` (empty message), `shape.1` (`no-length-check` says true), `foreign.0` (context), `trap.8` (`partial` says true).
- The samples stay the kit's toy programs: cb 0.2.0's `kit/tests/run_ci_dry_run.rs` (`the_sample_is_base_applied_to_toy_cases_a_and_e`) asserts they are the toy `BASE` on toy cases a and e, with no exception. `aiken-lms` replaced them only by adding a marker check to that kit test, which is not in `cb` 0.2.0's kit, and `J/kit/**` does not change here. Their first line becomes `-- The kit's toy BASE program applied to its case a, (I 2) and (I 3),` (likewise `e`, `(B #00) and (I 1)`); the program text is unchanged.
- `run-ci.sh`: lines 246 to 248 become `# The two lines below name the kit's toy BASE program, its cases a and e and the judge's own results for them: sample/base-case-{a,e}.uplc stay the toy's (kit/tests/run_ci_dry_run.rs pins them). A raw check of the executable; section 4 compares this challenge's programs.`; line 249 becomes `echo "== 2. raw sample: the kit's toy BASE (not in programs/) on toy cases a (I 2, I 3) and e (B #00, I 1) =="`; line 250 is unchanged; line 344 becomes `echo "== 4. agreement: the baseline and the broken programs on toy-cases.json, then the probes =="`. The duration comment (6 programs x 5 cases) stays true.

- [ ] **Step 1: Write the failing tests** in `differential_files.rs`, from `aiken-lms`'s: `the_programs_are_the_baseline_and_the_broken_patches` (unchanged logic: the names are `baseline` plus one per patch; each program holds its patch's added lines and is accepted by `read_program`); `the_cases_are_verify_cases_of_seed_1` with `CASE_IDS = ["salted.0", "length.0", "shape.1", "foreign.0", "trap.8"]` and only the `"cases"` key; `the_samples_carry_no_toy_marker` (neither sample contains `KIT-TOY`; the kit's test pins their programs); `run_ci_names_this_challenges_programs` (`run-ci.sh` has no `KIT-TOY` and holds the two new `echo` lines verbatim). No `write_samples`.
- [ ] **Step 2: Run** `cargo test --manifest-path challenges/plutus-slh-dsa/judge/Cargo.toml -p harness --test differential_files`. Expected: FAIL (the toy programs and cases).
- [ ] **Step 3: Write** the files; `cases --seed 1 --set verify | jq` selects the five cases.
- [ ] **Step 4: Run** all judge checks, including `-p uplc-kit` (`run_ci_dry_run` must pass untouched), and `bash -n J/differential/run-ci.sh`. `cb preflight plutus-slh-dsa --out target/preflight`: `kit placeholders` no longer names `run-ci.sh` or `sample/`. The Haskell run is CI-only.
- [ ] **Step 5: Commit** `plutus-slh-dsa: differential programs and cases are the challenge's`.

---

### Task 7: `challenge.toml` with its targets, `context.toml`, the four challenge docs; `cb preflight` clean

**Files:**
- Modify: `C/challenge.toml` (whole file below), `C/context.toml` (every field), `C/README.md`, `C/SUBMITTING.md`, `C/PROMPT.md`, `C/THREAT_MODEL.md` (every paragraph the kit marks `[KIT-TOY]`, and the challenge sections)

**Interfaces:**
- Consumes: `iface::CONTRACT`, `iface::CLASSES`, `iface::TIME_LIMITS` (Task 2); the seed-1000 numbers `slh_iface.rs` pins (Task 2); the wrapper numbers `slh_wrapper.rs` pins (Task 4); the broken-patch classes `slh_broken.rs` pins (Task 5); `build-program.sh` arguments (Task 2).
- Produces: the docs' command blocks that Task 8's `docs.test.sh` checks for this slug; the preflight check list Task 10 and Task 11 expect.

- [ ] **Step 1: Write the failing check.** `cb preflight plutus-slh-dsa --out target/preflight` must report exactly these 14 checks, in this order, all `pass`, `"blocked": false`: `threat model`, `kit placeholders` (detail `none`), `context` (`context.toml loads`), `path policy`, `baseline passes`, `salted inputs`, `baseline scores` (`fee_ratio = 1 in …`), `broken: off-by-one`, `broken: partial`, `broken: constant`, `broken: leaf-table-short`, `broken: no-length-check` (the three names `cb` fixes come first, then the others sorted), `determinism`, `hostable`. No `wall-time guard` row (the kit's bench reports no `guard`). And `grep -rnF '[KIT-TOY]' challenges/plutus-slh-dsa` prints nothing. And `grep -lF 'The secondary goal is a program that fits one transaction' challenges/plutus-slh-dsa/README.md challenges/plutus-slh-dsa/SUBMITTING.md challenges/plutus-slh-dsa/PROMPT.md` prints all three paths.
- [ ] **Step 2: Run** `cb preflight plutus-slh-dsa --out target/preflight; jq -r '.blocked, (.checks[] | "\(.name)\t\(.status)")' target/preflight/plutus-slh-dsa.json`. Expected: `kit placeholders` is `warn`, naming the five docs files (the scaffold's toy text); everything else as above.
- [ ] **Step 3: Implement.**

`C/challenge.toml`, whole file:

```toml
[challenge]
slug      = "plutus-slh-dsa"
family    = "resource"
direction = "maximise"
status    = "draft"          # draft | open | closed
kit       = "uplc"
runner    = "ubuntu-24.04"   # pinned image

[submissions]
mode            = "patch"
base            = "baseline"
editable        = ["program.flat.hex", "src/"]   # the scored program; src/ is kept for review, never built
max_patch_bytes = 262144
max_tree_bytes  = 1048576

[commands]
setup  = "./setup.sh"        # builds judge/ (trusted); there is no build step: a submission is data
verify = "./verifier/run"    # exit 0 + JSON {ok, detail}
score  = "./bench/run"       # JSON {metrics: {...}}

[objective]
expr                 = "fee_ratio"   # reference fee / candidate fee on the same salted workload
min_improvement_bips = 250           # the spike's variant spans 120 bips over 10 seeds; 250 is twice that

[inputs]
salted = true

[[targets]]
id         = "fits-one-tx"
label      = "Lowest score of a program that fits one transaction"
source     = "Mainnet limits and prices (judge/cost-model/mainnet.json) and the reference's mean fee on the seed-1000 workload"
status     = "derived"
comparable = "comparable"
value      = @FITS@
note       = "A program whose worst case fits one transaction (10,000,000,000 steps, 16,500,000 memory) costs at most 1,673,050 lovelace to run, plus its script bytes. Against the reference's mean of 7,646,339 lovelace that is at least this ratio, for a program of the baseline's size; each extra 1,000 bytes lowers it by about 0.04. Necessary, not sufficient: a higher score does not mean the program fits; fits_tx says."

[[targets]]
id         = "sha2-floor"
label      = "The sha2_256 calls alone"
source     = "About 2,125 sha2_256 calls per verification (FIPS 205, SLH-DSA-SHA2-128s) priced with the pinned cost model; counted by the challenge's Python reference"
status     = "composite"
comparable = "different"
value      = 86.9
note       = "About 1.22e9 steps of the sha2_256 builtin alone, about 87 times cheaper than the reference: no memory, no script bytes and none of the work around the hashes. Not a program; a ceiling no honest verifier reaches."

[[targets]]
id         = "cip-0206-builtin"
label      = "A native builtin at CIP-0206's quoted time"
source     = "CIP-0206 (cardano-foundation/CIPs PR #1300), Sizes and cost: SLH-DSA-SHA2-128s reference verify about 0.92 ms"
year       = 2026
status     = "composite"
comparable = "different"
value      = 115.3
note       = "0.92 ms turned into 920,000,000 steps by the convention that one step is one picosecond, priced at 0.0000721 lovelace a step, with no memory and no script bytes. The convention is not a costing: CIP-0206 says its times indicate relative cost only, and a real builtin's cost model would be calibrated from benchmarks."
```

Decisions: `fits-one-tx` is `derived` (the published fee formula at the published per-transaction limits) and `comparable`, not `exact`: with `exact` the site would print "the record beats it" for a record above 4.49 that still does not fit. `sha2-floor` and `cip-0206-builtin` are `composite` (an unpublished combination of published costs, issue #102's meaning) and `different` (neither is a program on this workload). `@FITS@` is computed, not typed: `python3 -I -c 'r=0.0577*76010554+0.0000721*44790228271+15*2077; print(f"{r:.2f} {r/(16.5e6*0.0577+10e9*0.0000721+15*2077):.4f}")'` (the reference's seed-1000 means, its 2,074 B charged as 2,077 B of CBOR at 15 lovelace a byte). Expected `7646339.42 4.4867`: assert the ratio is in (4.45, 4.53), then write `value = 4.49`. If it falls outside, stop and report: do not adjust. The 86.9 and 115.3 are 7,646,339.42 ÷ (1.22e9 × 0.0000721) and ÷ (9.2e8 × 0.0000721); recompute both with the same one-liner and write them to 1 decimal.

`C/context.toml` (all text below ends without the marker; limits: one_line ≤ 200 characters, paragraphs ≤ 1,500, lists ≤ 12):
- `one_line`: "Verify SLH-DSA-SHA2-128s (FIPS 205) signatures in a Plutus V3 script as cheaply as possible; the secondary goal is a program that fits one transaction."
- `stakes`: SLH-DSA is NIST's stateless hash-based signature, built on SHA-256 only, and `sha2_256` is a Plutus builtin, so a script can check one on mainnet today with no hard fork; unlike LMS (aiken-lms) the key holder tracks no state. CIP-0206 proposes a native builtin, which needs a hard fork and a calibrated cost model. The plain verifier costs about 7.6 ADA a signature and is about 4.9 times over one transaction's budget, so the challenge has a secondary goal beside the ranked score, a program that fits one transaction (`fits_tx` true; reported, never ranked); the best result also tells CIP-0206 what a builtin would save.
- `why_this_instance`: one parameter set, SLH-DSA-SHA2-128s (n 16, h 63, d 7, h′ 9, a 12, k 14, w 16): 32-byte key, 7,856-byte signature, the smallest signature of the SHA-2 sets (128f's 17,088 B does not fit a transaction). Pure mode, empty context, M′ = `0x00 ‖ 0x00 ‖ msg`, as CIP-0206. The score is the mean fee of verifying 64 fresh signatures under a fresh key (messages of 32 B, or 0 to 1,024 B); it says nothing about other parameter sets, pre-hash mode or contexts. For scale: `verifyEd25519Signature` costs about 53 million steps (#121); CIP-0206 quotes 0.84 ms for ML-DSA-44 and 0.92 ms for this set natively; ML-DSA cannot be built from today's builtins (no SHAKE).
- `cautions`, five items: (1) the record may not fit one transaction: `fits_tx` is on every row and nothing requires a record to fit; (2) a program over about 16,000 bytes could not be published as a reference script (the publishing transaction is itself capped at 16,384 bytes), though the judge accepts up to 16,384; (3) the score is the fee of running the verifier alone (execution plus its reference-script bytes); the signature's 8,104 bytes on the wire (7,856 inside Data, in 64-byte chunks) cost about 0.36 ADA of size fee at 44 lovelace a byte, which no metric includes; (4) aiken-lms's third caution verbatim (node run-time limits, THREAT_MODEL.md, Known judge limits); (5) the case generator is RustCrypto `slh-dsa` 0.2.0, first released 2026-12-03, checked against NIST's known-answer vectors, an independent Python verifier and OpenSSL.
- `sources`: `https://doi.org/10.6028/NIST.FIPS.205`; `https://github.com/cardano-foundation/CIPs/pull/1300`; `https://github.com/cardano-foundation/CIPs/tree/master/CPS-0027`; `https://github.com/usnistgov/ACVP-Server/tree/c719d09ba78c58c8a2083f0967c23fafb2e088bc`; `https://ethresear.ch/t/sphincs-minus-efficient-stateless-post-quantum-signature-verification-on-the-evm/25165`; `https://github.com/Ryun1/auto-research-challenge-builder/issues/121`.
- `[[metrics]]`: aiken-lms's 11 entries, same keys, labels, units and `better`, in the same order (`fee_ratio`, `exec_fee_ratio`, `ref_script_fee_lovelace`, `script_bytes`, `cpu_mean`, `mem_mean`, `cpu_max`, `mem_max`, `fits_tx`, `fidelity_wrapper_fee`, `fidelity_wrapper_exec_fee`) — the keys the kit's bench writes. Only `fidelity_wrapper_fee`'s note changes: "Reported, never ranked: the candidate run inside judge/wrapper/ (a stateless-lock Plutus V3 validator), execution plus the reference-script fee of both scripts; not the transaction's size fee."

`C/README.md`. The lead (its first paragraph is the site's description): "Make verifying an SLH-DSA-SHA2-128s signature (FIPS 205, hash-based, stateless and post-quantum) in a Plutus V3 script cost less in mainnet fees. A submission is a Plutus V3 program, flat-encoded, as hex text in `program.flat.hex`." then aiken-lms's other lead sentences with the slug changed. Section `## plutus-slh-dsa`, subsections in this order, each stating:
- `### The interface`: `λpk. λmsg. λsig. b`, three Data bytestrings `B pk` (32 B, `PK.seed ‖ PK.root`), `B msg`, `B sig` (7,856 B), `b` a V3 `bool` constant (not Data); `True` exactly for a valid signature in pure mode with an empty context; `False` for anything else of the right lengths; on a key that is not 32 B or a signature that is not 7,856 B, `False` or an evaluation error; out of budget is never an answer. Then `iface::CONTRACT` quoted verbatim.
- `### The cases`: the seven-class table of the spec's section 2 (class, cases, expect, what) with the counts of `iface::CLASSES` and the total 135, in order; the seven `edge` shapes; that a run uses four fresh keys from `CB_SEED`, that `mutation` starts with a twin of each of the 64 signatures the same run's bench scores (one bit flipped, so a program cannot answer `True` on a workload input without verifying it), and that verify stops at the first failing case; `judge/bin/cases --seed N --set verify|workload [--raw]`; every expectation checked against `judge/crosscheck/slh_ref.py`; the evidence: the five patches of `preflight/broken/` with the class `slh_broken.rs` pins for each, and the modelled wrong verifiers of `slh_mutants.py`, each failing a case on every seed 1 to 8; the six official vectors (two ACVP sigGen, one ACVP sigVer rejection, three CIP-0206) are self-tests of the judge, not verify cases.
- `### Scoring`: `fee_ratio` as aiken-lms words it (15 lovelace per byte of the program wrapped once as CBOR); "A submission must beat the record by at least 2.5% (`min_improvement_bips = 250`)", why (the spike's variant spans 120 bips over ten seeds); `fits_tx` reported, never ranked.
- `### Fitting one transaction`: opens with this sentence group verbatim: "The secondary goal is a program that fits one transaction: `fits_tx` true, meaning its worst workload case is within 10,000,000,000 steps and 16,500,000 memory. It is not ranked and nothing enforces it; the first valid submission whose row in `results.jsonl` has `fits_tx` true has reached it." Then: the baseline's worst case is 4.83 times the step limit and 4.93 times the memory limit; the judge evaluates under ten times those limits, so it can rank; a program that does not fit can score, land and hold the record; the `fits-one-tx` reference point (4.49) is necessary, not sufficient; the 16,000-byte publishing caution.
- `### Fidelity`: the wrapper (datum `B pk`, redeemer `B sig`, `msg = blake2b_256(serialiseData([ownRef, outputs]))`, unit on `True`, an error otherwise), its four cases, the numbers `slh_wrapper.rs` pins copied verbatim, the 0.36 ADA size fee it leaves out, and "What the wrapper is not" (an example, not an audited contract; no replay protection beyond `ownRef`; mock contexts).
- `### The baseline`: plain FIPS 205 in Aiken (`baseline/src/lib/slh.ak`, Aiken v1.1.21), 2,074 B of flat (2,077 charged); the seed-1000 table (mean 44,790,228,271 steps and 76,010,554 mem; worst 48,331,636,986 and 81,275,557; one transaction allows 10,000,000,000 and 16,500,000); 7.615 ADA mean execution fee; 2,132 SHA-256 calls on average (1,965 to 2,325), the builtin 2.7% of the steps; the headroom list of spec section 5 verbatim (seed block once; address prefixes once; words from a constant table instead of `integerToByteString`; digits with `indexByteString`; unroll or dispatch the chains; walk by offset); that midstate reuse is not expressible; the floor of about 2,125 calls, 1.22e9 steps. As illustration, not a target: building the seed block once and taking each chain's address words from a table gives `fee_ratio` about 2.32. The bar is the record (`results.jsonl`).
- `### sliceByteString and the judge's guard`, `### What never changes`: aiken-lms's text with this challenge's file names.
- `### Rebuilding the baseline`: with Aiken v1.1.21 and `./setup.sh` run here, `scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex plutus-slh-dsa slh slh_verify` gives `out.hex` byte-identical to `baseline/program.flat.hex` (sha256 of the flat bytes `26f3adb60381285993d2ae4cc3e69d6e38b79332c32808c81fc35f7b53ed7eed`); CI never builds Aiken.
- The kit's sections: each `[KIT-TOY]` paragraph rewritten as aiken-lms's README rewrote the same one. Time limits: 90 s a case, verify 120 s + 4 s a case = 660 s for 135 cases, each bench program 376 s (64 cases), the wrapper phase 136 s (4 cases), and why they are raised (an honest case sits at half the evaluation cap); `verifier/run`'s example becomes `"135 cases passed: salted 16, length 3, edge 7, shape 6, foreign 4, mutation 67, trap 32"`; the Layout rows name `slh.rs`, `cases.rs`, `slh_*.rs` tests, `slh_ref.py`, `slh_mutants.py`, `openssl-check.sh`, `vectors/`, the five broken patches. The marker named in prose is written as aiken-lms does ("KIT-TOY in square brackets").

`C/SUBMITTING.md`: aiken-lms's sections in its order (intro with the contract; In short; What you must beat, and what you can build on; 1. Get a copy to edit; 2. Edit the program; 3. Check it locally; 4. Open a pull request; What the judge refuses; How it is scored, which adds the secondary-goal text of the README's "Fitting one transaction" verbatim and one sentence on the 4.49 reference point). "In short" names both goals. Every `aiken-lms` becomes `plutus-slh-dsa`, `1.01` becomes `1.025`, and "1%" becomes "2.5%". Its fenced blocks, `sh`, in this order:
1. set-up: `ID=yourlogin-short-name` / `gh repo fork Ryun1/cardano-pq-challenges --clone` / `cd cardano-pq-challenges` / `scripts/get-cb.sh && export PATH="$PWD/.cb/bin:$PATH"` / `[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work plutus-slh-dsa`
2. the last of those lines alone;
3. after-editing: `ID=yourlogin-short-name` / `[ "$ID" != yourlogin-short-name ] && cb patch plutus-slh-dsa --id "$ID" --summary "what changed, in one line" && cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch" && grep -q '^  "status": "valid"' score.json && git add "challenges/plutus-slh-dsa/submissions/$ID.patch" && git commit -m "plutus-slh-dsa: $ID" && git push -u origin "$ID" && gh pr create --fill --base main`
4. `cb work plutus-slh-dsa`
5. building with Aiken: `(cd challenges/plutus-slh-dsa && ./setup.sh)` / `scripts/dev/build-program.sh work/plutus-slh-dsa/src work/plutus-slh-dsa/program.flat.hex plutus-slh-dsa slh slh_verify` / `rm -rf work/plutus-slh-dsa/src/build work/plutus-slh-dsa/src/aiken.lock work/plutus-slh-dsa/src/plutus.json`
6. `challenges/plutus-slh-dsa/judge/bin/uplc-judge import program.uplc --out work/plutus-slh-dsa/program.flat.hex`
7. `cb patch plutus-slh-dsa --id "$ID" --summary "what changed, in one line"` / `cb score plutus-slh-dsa --patch "challenges/plutus-slh-dsa/submissions/$ID.patch"`

The prose must contain `cb work plutus-slh-dsa --from`, `challenges/plutus-slh-dsa/submissions/`, `results.jsonl` and `--against-record`, and state that the module is `slh` and the function `slh_verify` (rename yours, or pass your names to `build-program.sh`).

`C/PROMPT.md`: aiken-lms's sections (The program and its interface, with `iface::CONTRACT` verbatim; What you may edit, with block 5's build command and deletions in inline code; What you must beat; Commands; How the fee is computed; What the judge refuses). Its blocks: set-up = SUBMITTING's block 1 without the `gh repo fork` and `cd` lines; the guarded line alone; `(cd challenges/plutus-slh-dsa && ./setup.sh)` / `challenges/plutus-slh-dsa/judge/bin/uplc-judge check work/plutus-slh-dsa/program.flat.hex` / `challenges/plutus-slh-dsa/judge/bin/uplc-judge import program.uplc --out work/plutus-slh-dsa/program.flat.hex`; SUBMITTING's block 3 byte for byte. Same four facts in prose. "What you must beat" states the secondary goal with the README's text verbatim and says where to read `fits_tx`: `jq .metrics.fits_tx score.json`.

`C/THREAT_MODEL.md`, cb's template questions and aiken-lms's extra sections, answered:
- Finite or reusable inputs: fresh; the contract verbatim; 135 cases from `CB_SEED` under four fresh keys and the workload's key, in class order, each class with the shortcut it stops (spec section 2); 64 workload signatures under another fresh key, every one must be `True`.
- Caching or precomputation: no; keys, messages and signatures come from the seed; no public vector is a case; nothing to key a table on.
- Reading the reference, seed or expected output; timing tricks; writing the score file: aiken-lms's three answers, unchanged.
- What the judge defends against: aiken-lms's list with this challenge's limits (90 s a case; 660 s verify; 376 s per bench program; 136 s wrapper), all inside `cb`'s 3,600 s.
- Interface vs real use: partly; Data arguments, PV 11, mainnet prices, 15 lovelace a byte; a verifier, not a validator; the stateless-lock wrapper and what its fee leaves out (mock contexts; the signature's 8,104 B ≈ 0.36 ADA size fee); a record may not fit one transaction, and above about 16,000 B could not be published; neither is enforced.
- Known bound or headroom: about 2,125 `sha2_256` calls, 1.22e9 steps, the builtin 2.7% of the baseline; the spike's variant 2.33; the 4.49 fitting bound; no tighter bound claimed.
- Large outlier: promoted automatically; Who reviews: nobody before promotion, the maintainer afterwards; the Haskell differential must have run and agreed.
- Known judge limits and divergences: aiken-lms's text, plus: `fits_tx` and the publishing size are reported, not enforced; the generator crate is two days old (exact pin, `tc159` byte for byte, three independent verifiers); OpenSSL is checked locally only; a program that skips verification when a hash of all three arguments falls under a threshold passes a verify run with a small probability (about 1 in 50 for a 2.5% gain, on each of the three seeds a submission meets), and a wrong entry in the middle of an address table is caught by chance only (spec, Risks).
- The workflows, Parked: front-running, What the pipeline does not prevent, Not covered: aiken-lms's text, slug changed, plus "Accept drains challenges in slug order: this challenge's patches wait behind aiken-lms's".

- [ ] **Step 4: Run** Step 2's command and `grep -rnF '[KIT-TOY]' challenges/plutus-slh-dsa`. Expected: the 14 checks of Step 1, all `pass`, `false` for `blocked`; the marker grep prints nothing; Step 1's secondary-goal grep prints the three paths. Then the judge checks of the Global Constraints (no judge file changed: they pass as after Task 6).
- [ ] **Step 5: Commit** `plutus-slh-dsa: targets, context.toml and the challenge docs`.

---

### Task 8: Repository scripts: one cross-check per challenge, the docs test over every challenge, CI's challenges job at 90 minutes

**Files:**
- Modify: `scripts/test/ci-scripts.test.sh` (a Preflight section, three tests), `scripts/ci/preflight.sh` (the cross-check step and the header), `scripts/test/docs.test.sh` (every challenge's docs), `.github/workflows/ci.yml` and `scripts/test/fixtures/workflows/good/ci.yml` (`challenges` job `timeout-minutes: 45` → `90`, both)

**Interfaces:**
- Consumes: `J/crosscheck/slh_ref.py --check -` (Task 1); `cases --seed 7 --set verify --raw` (Task 2); Task 7's blocks.
- Produces: Preflight's crosscheck row text, which Task 11 reads: `cases --seed 7 --set verify --raw \| slh_ref.py --check -`.

- [ ] **Step 1: Write the failing tests.** In `ci-scripts.test.sh`, a section `# ---------------------------------------------------------------- preflight.sh` before the rehearsal section. Helper `preflight_repo`: `repo/scripts/ci/` with `cp "$CI"/*.sh`; `repo/challenges/toy/challenge.toml` (`[challenge]\nslug = "toy"\n`); `repo/challenges/toy/setup.sh` (`#!/bin/sh` / `exit 0`, mode 755); `repo/challenges/toy/judge/bin/cases` printing `{"cases":[]}` (mode 755); `repo/challenges/toy/judge/crosscheck/`. Helper `ref_py <file>`: a Python file there that reads stdin, creates `$FAKE/ran-<its basename>` and prints `{"ok": true, "n": 0, "mismatches": []}`. Helper `run_preflight`: `(cd repo && SLUG=toy scripts/ci/preflight.sh) >log 2>&1`, exit status kept (off a runner the uplc and Koios steps fail; fake-cb answers `preflight` with exit 98: only the crosscheck row is under test). Every test calls `fake_dir` first; the summary is `repo/preflight-out/summary.md`.
  - `test_preflight_crosscheck_runs_the_one_ref`: `toy_ref.py` and `toy_mutants.py`. Expect the row `` | crosscheck | `cases --seed 7 --set verify --raw \| toy_ref.py --check -` | 0 | passed | ``; `fake/ran-toy_ref.py` exists, `fake/ran-toy_mutants.py` does not; `jq -r .ok repo/preflight-out/crosscheck.json` is `true`; the `::error::preflight toy: failed:` line does not contain `crosscheck`.
  - `test_preflight_crosscheck_skipped_without_a_ref`: `toy_mutants.py` only. Expect `` | crosscheck | `*_ref.py --check` | - | skipped: no judge/crosscheck/*_ref.py | ``; no `fake/ran-*`; the failed list lacks `crosscheck`.
  - `test_preflight_crosscheck_fails_with_two_refs`: `a_ref.py`, `b_ref.py`. Expect the row `` | crosscheck | `*_ref.py --check` | - | failed: more than one judge/crosscheck/*_ref.py: a_ref.py b_ref.py | ``; no `fake/ran-*`; the `::error::` line contains ` crosscheck`.
  Then make the docs test's gap visible: in `C/SUBMITTING.md`, change the guarded line of block 2 from `cb work plutus-slh-dsa` to `cb work aiken-lms` (`sed '…' f >f.tmp && mv f.tmp f`).
- [ ] **Step 2: Run** `bash scripts/test/ci-scripts.test.sh preflight_crosscheck` and `scripts/test/docs.test.sh`. Expected: the three tests FAIL (today's script looks for `lms_ref.py` and says `skipped: no judge/crosscheck/lms_ref.py`); the docs test PASSES with the mutation in place (it reads aiken-lms's docs only). Restore: `git checkout -- challenges/plutus-slh-dsa/SUBMITTING.md`.
- [ ] **Step 3: Implement.**
  - `preflight.sh`: before the steps, collect `judge/crosscheck/*_ref.py` with a `for f in "$j"/crosscheck/*_ref.py; do [ -f "$f" ] || continue; …` loop into `nref` (count), `ref` (the path) and `refs` (space-led basenames). `s_crosscheck` runs `python3 -I "$ref" --check -`. The step becomes a `case $nref`: `0)` `row crosscheck '*_ref.py --check' - 'skipped: no judge/crosscheck/*_ref.py'`; `1)` `step crosscheck "cases --seed 7 --set verify --raw \| ${ref##*/} --check -" s_crosscheck`; `*)` `row crosscheck '*_ref.py --check' - "failed: more than one judge/crosscheck/*_ref.py:$refs"`, `failed="$failed crosscheck"`, and the same sentence on stdout after `-- crosscheck:`. Nothing is run in that case. The header's step list says "the one judge/crosscheck/*_ref.py (none: skipped; more than one: failed, none run)"; the comment above `s_crosscheck` says "the reference's mismatch".
  - `docs.test.sh`: `CHALLENGE_DOCS` and `BLOCK_DOCS` are built, not literal: `SLUGS` from `challenges/*/challenge.toml` (the loop the facts section already has, moved up; none found: exit 1 with a message); `CHALLENGE_DOCS` = `challenges/<s>/SUBMITTING.md challenges/<s>/PROMPT.md` for each; `BLOCK_DOCS="README.md CONTRIBUTING.md$CHALLENGE_DOCS"`; `README_SLUG=aiken-lms` (the README's "Enter" blocks are that challenge's). The block comparisons from `rk=README_md sk=…` to the end of the PROMPT.md checks move into `challenge_blocks <slug>`, which sets `sk`/`pk` from the slug, writes `$T/guard-<slug>.sh` with `[ "$ID" != yourlogin-short-name ] && git switch -c "$ID" && cb work <slug>`, finds `setup`/`after`, checks the after-editing block for `cb patch <slug> `, and names the file (`challenges/<slug>/SUBMITTING.md`) in every ok/FAIL line; it is called once per slug, and for `README_SLUG` it also leaves `readme_setup`, `readme_after` and `readme_sk` for the README checks, which follow unchanged in substance. The facts loop takes the slug from each path (`s=${f#challenges/}; s=${s%%/*}`) and wants `cb work $s --from`, `challenges/$s/submissions/`, `results.jsonl`, `--against-record`. The header's "commands", "blocks" and "facts" paragraphs say "every challenge's SUBMITTING.md and PROMPT.md" and "README.md's blocks are aiken-lms's SUBMITTING.md's first blocks". No associative arrays (bash 3.2).
  - `ci.yml`, both copies: the `challenges` job's `timeout-minutes: 90`. `workflows.test.sh` pins no value: only the byte-identical `good/` copy.
- [ ] **Step 4: Run** `bash scripts/test/ci-scripts.test.sh` (all pass, three more than before), `scripts/test/workflows.test.sh`, `scripts/test/docs.test.sh` and `scripts/test/lint.sh`. Expected: PASS; the docs test prints ok lines for both slugs. Then the test of the test, each mutation followed by `scripts/test/docs.test.sh` and `git checkout -- <file>`: (a) Step 1's mutation → `FAIL blocks: challenges/plutus-slh-dsa/SUBMITTING.md does not give the guarded line as a block of its own`; (b) `--against-record` deleted from `C/PROMPT.md` → `FAIL facts: challenges/plutus-slh-dsa/PROMPT.md does not mention '--against-record' …`; (c) `cb patch plutus-slh-dsa` → `cb patch aiken-lms` in `C/PROMPT.md`'s after-editing block → a FAIL naming that file's after-editing block; (d) `C/PROMPT.md` moved away → `FAIL files: challenges/plutus-slh-dsa/PROMPT.md is missing`; (e) README.md's guarded line changed to `cb work plutus-slh-dsa` → `FAIL blocks: README.md does not give the guarded line as a block of its own`. Any mutation that passes: stop and report. After the five, `git status --porcelain` shows only this task's files.
- [ ] **Step 5: Commit** `scripts: Preflight runs the challenge's one *_ref.py; the docs test reads every challenge; CI's challenges job 90 minutes`.

---

### Task 9: Repository docs: `README.md`, `SECURITY.md`, `MAINTAINING.md`

**Files:**
- Modify: `README.md` (the challenges table row; one paragraph in "Enter aiken-lms"), `SECURITY.md` (one list item), `MAINTAINING.md` (step 3 of "Launching a challenge"; "Adding a second challenge" replaced)

**Interfaces:**
- Consumes: Task 8's docs test and its 90-minute timeout; Task 2's `build-program.sh` form.
- Produces: the README row Task 11 changes to "open".

- [ ] **Step 1: Write the failing check.** `scripts/test/docs.test.sh` must still pass with the text below, and these greps must each print one line: `` grep -F '| [`plutus-slh-dsa`](challenges/plutus-slh-dsa/) | draft' README.md ``, `grep -F 'challenges/plutus-slh-dsa/THREAT_MODEL.md' SECURITY.md`, `grep -F '90-minute timeout' MAINTAINING.md`, `grep -F '*_ref.py' MAINTAINING.md`.
- [ ] **Step 2: Run** the four greps. Expected: FAIL (no output).
- [ ] **Step 3: Implement.** Exact text:
  - `README.md`, the `plutus-slh-dsa` row becomes: `` | [`plutus-slh-dsa`](challenges/plutus-slh-dsa/) | draft: opens after its launch checks | Make a Plutus V3 program that verifies one SLH-DSA-SHA2-128s signature (FIPS 205) cheaper to run on mainnet. The score is `fee_ratio`: the baseline's fee over yours (higher is better). | ``
  - `README.md`, after the paragraph that links aiken-lms's `SUBMITTING.md`, `PROMPT.md` and `README.md`: "The same steps enter `plutus-slh-dsa` once it is open: put `plutus-slh-dsa` in place of `aiken-lms` everywhere in both blocks. Its [`SUBMITTING.md`](challenges/plutus-slh-dsa/SUBMITTING.md) gives them written out, and its [`README.md`](challenges/plutus-slh-dsa/README.md) states its contract. Until then the gate refuses a submission to it." No new fenced block in `README.md` (its blocks must stay aiken-lms's).
  - `SECURITY.md`, after the aiken-lms item: `` - plutus-slh-dsa: [`challenges/plutus-slh-dsa/THREAT_MODEL.md`](challenges/plutus-slh-dsa/THREAT_MODEL.md) ``
  - `MAINTAINING.md`, "Launching a challenge" step 3 becomes: "Open it: a pull request that sets `status = \"open\"` and, if `site.toml` lists the slug under `[[upcoming]]`, removes that entry (otherwise the site lists it once and warns on every build)."
  - `MAINTAINING.md`, "## Adding a second challenge" is replaced by "## More than one challenge" with this text: "The repository has two challenges, aiken-lms and plutus-slh-dsa, and every workflow takes the slug from the pull request or the dispatch. What is shared, or still written for one challenge:" then the items: (1) "Accept drains challenges in slug name order: it always takes the oldest pending patch of the first challenge (by name) that has one, so plutus-slh-dsa's landed patches wait while aiken-lms has one pending." (2) "CI's challenges job checks every challenge's judge in one job (`scripts/ci/check-challenges.sh`, 90-minute timeout); plutus-slh-dsa's judge tests take most of it. Run the script before any pull request that touches a judge." (3) "`scripts/dev/rehearse.sh` rehearses aiken-lms only (its slug is fixed in the script). `scripts/test/docs.test.sh` checks every challenge's `SUBMITTING.md` and `PROMPT.md`; the README's "Enter aiken-lms" blocks are compared with aiken-lms's only." (4) "Preflight's cross-check runs the challenge's one `judge/crosscheck/*_ref.py` (`lms_ref.py`, `slh_ref.py`) on the verify cases of seed 7. With none the step is skipped; with two or more it fails and runs none. Other files there, such as the modelled wrong verifiers, are run by the harness tests, not by Preflight." (5) "`scripts/dev/build-program.sh` builds an Aiken project with a challenge's judge: `scripts/dev/build-program.sh <project> <out> [<slug> <module> <function>]`, by default `aiken-lms lms hss_verify`; for plutus-slh-dsa, `scripts/dev/build-program.sh challenges/plutus-slh-dsa/baseline/src out.hex plutus-slh-dsa slh slh_verify`. It needs that challenge's `./setup.sh` run first." (6) "The daily limit counts an account's Submission runs across all challenges."
- [ ] **Step 4: Run** the four greps (one line each), `scripts/test/docs.test.sh` (PASS; its link check resolves the three new links) and `scripts/test/lint.sh` (PASS).
- [ ] **Step 5: Commit** `docs: plutus-slh-dsa in the README, SECURITY and MAINTAINING; what is still single-challenge`.

---

### Task 10: Local acceptance; push and the draft pull request

**Files:**
- Create (outside the repository, never committed): `/Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/ryun1-seed-block-once.patch`, `/Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/timings.md`

**Interfaces:**
- Consumes: Tasks 1 to 9; the spike's `slh/lib/slh_v1.ak`.
- Produces: the live submission's patch (Task 11); measured times (Tasks 11, 12); the open pull request number `<pr1>`.

- [ ] **Step 1: Write the failing check.** `test -f /Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/ryun1-seed-block-once.patch` must succeed and `git -C /Users/ryan/auto-research/cardano-pq-challenges-slh status --porcelain` must print nothing.
- [ ] **Step 2: Run** it. Expected: FAIL (no patch yet).
- [ ] **Step 3: Implement and measure**, from the worktree root, `export PATH="$PWD/.cb/bin:$PATH"`:
  1. `df -h .`: at least 10 GB free (two judges build). Less: stop and hand the maintainer the list of what to clear; delete nothing.
  2. `{ date; scripts/ci/check-challenges.sh; date; } 2>&1 | while IFS= read -r l; do printf '%s %s\n' "$(date +%T)" "$l"; done | tee "${TMPDIR:-/tmp}/check-challenges.log"`. Expected last line `check-challenges.sh: 2 challenge(s) passed`. Each challenge's wall time is the time from its `=== <slug>: judge` line to the next slug's (or the end). If plutus-slh-dsa's exceeds 40 minutes here, stop and report: the runner is slower and the job has 90.
  3. The round trip, as a participant: `cb work plutus-slh-dsa`; `sed 's/^pub fn slh_verify_v1(/pub fn slh_verify(/' /Users/ryan/auto-research/plutus-slh-dsa-spike/slh/lib/slh_v1.ak >work/plutus-slh-dsa/src/lib/slh.ak` (the file becomes module `slh`, as its path names it; its one public function is renamed so the baseline's `lib/slh_tests.ak`, which imports `slh.{slh_verify}`, still compiles; checked: the build is then byte-identical to the spike's `out/v1.flat.hex`); `(cd challenges/plutus-slh-dsa && ./setup.sh)`; `scripts/dev/build-program.sh work/plutus-slh-dsa/src work/plutus-slh-dsa/program.flat.hex plutus-slh-dsa slh slh_verify`. Assert the flat bytes: `tr -d ' \n' <work/plutus-slh-dsa/program.flat.hex | xxd -r -p | shasum -a 256` is `c8e2e8734b6fb21c630514654edc13c6da58e5e521e6e2495eafc4452b970a52` and 2,104 bytes. Otherwise stop and report.
  4. With the build's leftovers still there (`work/plutus-slh-dsa/src/build/`, `src/aiken.lock`): `cb patch plutus-slh-dsa --id ryun1-seed-block-once --summary "PK.seed block built once; WOTS chains build the address prefix once and take hash addresses from a table"`. Expected: refused (non-zero exit, naming a file under `src/build/`), no patch file written. If it writes a patch, stop and report (a Review Focus item). Then `rm -rf work/plutus-slh-dsa/src/build work/plutus-slh-dsa/src/aiken.lock work/plutus-slh-dsa/src/plutus.json` and run the same `cb patch` again: it lists `program.flat.hex` and `src/lib/slh.ak` under "The patch carries", nothing else.
  5. `cb score plutus-slh-dsa --patch challenges/plutus-slh-dsa/submissions/ryun1-seed-block-once.patch`; `jq -r '.status, .value, .metrics.fits_tx, .metrics.script_bytes' score.json`. Expected: `valid`, a value in (2.30, 2.34), `false`, `2104`. Outside the interval: stop and report; do not adjust. Then `mv challenges/plutus-slh-dsa/submissions/ryun1-seed-block-once.patch /Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/` (the `submissions/` directory keeps only what it had).
  6. Each broken patch: `cb score plutus-slh-dsa --patch challenges/plutus-slh-dsa/preflight/broken/<name>.patch --out "${TMPDIR:-/tmp}/broken-<name>.json"` for the five names; each `status` is `rejected` with `reason` `verify failed`, and `.verify.detail` names the class `slh_broken.rs` pins (`salted[0]`, `trap[8]`, `shape[0]`, `shape[1]`; for `leaf-table-short` the valid case Task 5's test computes).
  7. `OPENSSL=/opt/homebrew/bin/openssl challenges/plutus-slh-dsa/judge/crosscheck/openssl-check.sh` (OpenSSL ≥ 3.5): 20 accepted, 20 rejected, byte-identical deterministic signatures, exit 0.
  8. `scripts/test/docs.test.sh` and `scripts/test/lint.sh`: PASS. `rm -rf work/plutus-slh-dsa work/plutus-slh-dsa.from score.json`.
  Record in `timings.md`: the date, the host (`sysctl -n machdep.cpu.brand_string`), each challenge's check-challenges wall time, `cb score`'s `verify.secs` and the score wall time of step 5, and `cb preflight`'s `peaks` from `preflight-out/plutus-slh-dsa.json` (written by step 2; the directory is git-ignored).
- [ ] **Step 4: Run** Step 1's check. Expected: PASS.
- [ ] **Step 5: Push and open the pull request — only when the maintainer says so in this session.** Nothing to commit (Task 10 changes no tracked file). Then: `git -C /Users/ryan/auto-research/cardano-pq-challenges-slh push -u origin plutus-slh-dsa` and

```sh
gh pr create --repo Ryun1/cardano-pq-challenges --base main --head plutus-slh-dsa --draft \
  --title "plutus-slh-dsa: SLH-DSA-SHA2-128s verification in Plutus V3 (draft)" --body-file - <<'EOF'
Adds the second challenge, plutus-slh-dsa, at status = "draft": the gate refuses submissions to it until a later pull request opens it.

- A judge made from the UPLC kit of cb 0.2.0: 135 verify cases in seven classes from a fresh seed, a 64-signature workload, a stateless-lock wrapper, five broken patches, an independent Python FIPS 205 verifier and a model of wrong verifiers checked on seeds 1 to 8. Official ACVP and CIP-0206 vectors are self-tests of the judge.
- Baseline and reference: a plain FIPS 205 verifier in Aiken, 2,074 bytes; about 4.9 times over one transaction, scored under the kit's ten-times evaluation cap. min_improvement_bips = 250.
- Repository: Preflight runs a challenge's one judge/crosscheck/*_ref.py; the docs test checks every challenge's SUBMITTING.md and PROMPT.md; CI's challenges job has 90 minutes.

After the merge: Preflight with slug=plutus-slh-dsa, then Accept with baseline=plutus-slh-dsa, then a pull request that opens it. A "Refused by the gate" comment from the Submission workflow on this pull request is expected.
EOF
```

If a settings rule denies the push or the `gh pr create`, hand the maintainer these two commands as written; do not retry another way. Record the pull request number as `<pr1>` in `timings.md`.

---

### Task 11: Launch

**Files:**
- Modify (second pull request, branch `open-plutus-slh-dsa`): `C/challenge.toml` (`status = "open"`), `README.md` (the row), `site.toml` (the `[[upcoming]]` entry for the slug removed)
- Modify (outside the repository): `/Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/timings.md`

**Interfaces:**
- Consumes: `<pr1>`, the patch in the admin directory, Task 10's times.
- Produces: the baseline line of `C/results.jsonl` on `main`; the open challenge; the first record; runner timings for Task 12.

Every command is run by the maintainer, or by the agent only after the maintainer says so for that command in the session. `R` is `--repo Ryun1/cardano-pq-challenges`.

- [ ] **Step 1: Merge `<pr1>` (maintainer).** `gh pr checks <pr1> R` shows lint, challenges and rehearsal passed (the Submission run's "Refused by the gate" comment is expected: status draft, more than one file). Then `gh pr ready <pr1> R` and `gh pr merge <pr1> R --squash --admin`. Read back: `gh run list R --workflow ci.yml --branch main --limit 1 --json databaseId` → `<ci>`; after it ends, `gh run view <ci> R --json jobs --jq '.jobs[] | [.name, .startedAt, .completedAt, .conclusion] | @tsv'`; write the challenges job's duration to `timings.md`. Over 75 minutes: report it (the job has 90), and go on.
- [ ] **Step 2: Preflight (maintainer dispatches).** `gh workflow run preflight.yml R -f slug=plutus-slh-dsa`; `gh run list R --workflow preflight.yml --limit 1 --json databaseId` → `<pf>`; `gh run watch <pf> R --exit-status`; `gh run download <pf> R -n preflight -D "${TMPDIR:-/tmp}/preflight-<pf>"`. Every row of the run summary must read `passed`: cb-preflight (its JSON as Task 7 Step 1, on the runner), setup, fetch-uplc, run-ci (every run agreed; the divergence probes as expected), diff-seed-1 and diff-fresh (`{"ran": true, "ok": true, "detail": "203 cases agree"}`: 135 verify, 64 workload, 4 wrapper), crosscheck (row `cases --seed 7 --set verify --raw \| slh_ref.py --check -`; `crosscheck.json` `ok` true, `n` 135), koios. Stop rules: any budget disagreement (`failed: disagreement` in run-ci or a differential) stops the launch: report the first disagreeing case and both budgets from the artifact; do not retry, do not dispatch Accept. Any other failed row: stop and report. Duration of each differential: in `gh run view <pf> R --log`, from the `::group::diff-seed-1` line's timestamp to `-- diff-seed-1: exit`. Over 40 minutes for either: stop and report before Accept, because Accept's differential job (75 minutes, setup plus one differential) would time out on a landed program as costly as the baseline; the fix is a workflow change in its own pull request. Record the run's duration (`gh run view <pf> R --json startedAt,updatedAt`), both differentials' durations and the JSON's `peaks` and `laptop` in `timings.md`.
- [ ] **Step 3: Record the baseline (maintainer dispatches).** `gh workflow run accept.yml R -f baseline=plutus-slh-dsa`; watch it as above. Expected jobs: plan, score (two runs, sandboxed), differential skipped, record, next. `git -C /Users/ryan/auto-research/cardano-pq-challenges-slh fetch origin` then `git -C … log -1 --format=%s origin/main` is `results: plutus-slh-dsa baseline [skip actions]`, and `git -C … show origin/main:challenges/plutus-slh-dsa/results.jsonl | jq -c '{stage, status, value, b: .min_improvement_bips, runs: [.runs[] | {sandboxed, status, fits: .metrics.fits_tx, v: .verify_detail}]}'` prints one line with `stage` and `status` `baseline`, `value` 1, `b` 250, two runs each `sandboxed` true, `status` `valid`, `fits` false and `verify_detail` naming `135 cases passed: salted 16, length 3, edge 7, shape 6, foreign 4, mutation 67, trap 32`. Anything else: stop and report.
- [ ] **Step 4: The opening pull request.** In the worktree: `git switch -c open-plutus-slh-dsa origin/main`. Edits: `status    = "open"` in `C/challenge.toml`; the README row becomes `` | [`plutus-slh-dsa`](challenges/plutus-slh-dsa/) | open ([site page](https://ryun1.github.io/cardano-pq-challenges/plutus-slh-dsa/)) | Make a Plutus V3 program that verifies one SLH-DSA-SHA2-128s signature (FIPS 205) cheaper to run on mainnet. The score is `fee_ratio`: the baseline's fee over yours (higher is better). | ``; the README paragraph of Task 9 loses "once it is open" and its last sentence; `site.toml`'s `[[upcoming]]` block with `slug = "plutus-slh-dsa"` is deleted with its blank line. Check: `cb preflight plutus-slh-dsa --out target/preflight` (14 checks pass; `kit placeholders` would now fail on any toy text), `scripts/test/docs.test.sh` (PASS: the slug is still named, now as a challenge). Commit `plutus-slh-dsa: open`. With the maintainer's go-ahead: `git push -u origin open-plutus-slh-dsa`; `gh pr create R --base main --head open-plutus-slh-dsa --title "plutus-slh-dsa: open" --body "Opens plutus-slh-dsa: Preflight run <pf> passed and the baseline is recorded on main. Removes its upcoming entry from site.toml."`. After CI passes, the maintainer: `gh pr merge <pr2> R --squash --admin`.
- [ ] **Step 5: The site.** The merge starts the Site workflow (push to `main`); `gh run list R --workflow site.yml --limit 1` then watch it. On `https://ryun1.github.io/cardano-pq-challenges/`: plutus-slh-dsa listed once, as open, not under upcoming. On `…/plutus-slh-dsa/`: the description is the first paragraph of `C/README.md`; the record is the baseline (1.0); "Reference points" lists the three targets, each "context only"; the Enter blocks name `plutus-slh-dsa`. `cb` 0.2.0 draws targets only in that table, not on the chart (`pages/chart.rs`); if a target nonetheless appears on the chart and flattens it, keep only `fits-one-tx` in a follow-up pull request and note it in `timings.md`.
- [ ] **Step 6: The first live submission (maintainer).** The owner cannot fork their own repository, so, as aiken-lms's first record did, from a branch of the repository: `git switch -c ryun1-seed-block-once origin/main`; `cp /Users/ryan/auto-research/cardano-pq-challenges-admin/plutus-slh-dsa/ryun1-seed-block-once.patch challenges/plutus-slh-dsa/submissions/`; `cb score plutus-slh-dsa --patch challenges/plutus-slh-dsa/submissions/ryun1-seed-block-once.patch` (valid, (2.30, 2.34)); `git add` that file; `git commit -m "plutus-slh-dsa: ryun1-seed-block-once"`; `git push -u origin ryun1-seed-block-once`; `gh pr create R --fill --base main`. A correct outcome, with no click: a Submission run (gate ok, sandboxed score valid); a Comment run that posts the score comment (`fee_ratio` in (2.30, 2.34), `fits_tx` false), lands commit `submission: plutus-slh-dsa/ryun1-seed-block-once (PR #<n>)` and closes the pull request; an Accept run (plan, two scores, differential `203 cases agree`, record) ending in `results: plutus-slh-dsa ryun1-seed-block-once promotion promoted [skip actions]`, whose line has `status` `promoted` and `value` in (2.30, 2.34); the site shows the record. Any other verdict: stop and report with the run ids. Delete the branch afterwards: `git push origin --delete ryun1-seed-block-once`.
- [ ] **Step 7: Record** in `timings.md`: every run id, the CI challenges job, Preflight and Accept durations, and the record's value. Nothing is committed to the public repository by this step.

---

### Task 12: Builder repository: `candidates/plutus-slh-dsa.toml`, `cb rank`, #121 closed out

**Files:**
- Create (builder repo, worktree `/Users/ryan/auto-research/auto-research-challenge-builder/.claude/worktrees/candidate-slh`, branch `candidate-plutus-slh-dsa` from `origin/main`): `candidates/plutus-slh-dsa.toml`

**Interfaces:**
- Consumes: the spike's `RESULTS.md`; `timings.md` (Tasks 10, 11).
- Produces: a ranked candidate; the text for #121.

- [ ] **Step 1: Write the failing check.** `cb rank --dir candidates` (the pinned 0.2.0: `/Users/ryan/auto-research/cardano-pq-challenges-slh/.cb/bin/cb`) must list `plutus-slh-dsa` with status `ranked`, total `84.0`, laptop `5`, hostable `yes`, at rank 2 (after `ecdsafail` 86.0, before `pedersen` 78.0).
- [ ] **Step 2: Run** it. Expected: FAIL (no such row; seven candidates).
- [ ] **Step 3: Implement** the file. A head comment: "Measured by the spike of 2026-12-05 (Apple M2) and the launch runs named below; values marked estimate are unmeasured." Then:
  - `[candidate]`: `slug = "plutus-slh-dsa"`, `title = "Cardano: SLH-DSA-SHA2-128s verification in Plutus V3 (FIPS 205)"`, `family = "resource"`, `direction = "maximise"` (`fee_ratio`), `category = "uplc"`, `url = "https://github.com/Ryun1/cardano-pq-challenges/tree/main/challenges/plutus-slh-dsa"`, `editable = ["program.flat.hex", "src/"]`, `min_improvement_bips = 250`.
  - Gates, all `pass = true`: `verifiable` — "135 seeded cases in seven classes checked against an independent stdlib Python FIPS 205 verifier (Preflight run <pf>: 135 agree); five broken patches rejected; modelled wrong verifiers each fail on seeds 1 to 8"; `scalar_objective` — "fee_ratio from deterministic ExUnits: the reference against itself is exactly 1.0 (spike, seed 2000); the Haskell differential agrees on 203 cases on two seeds (run <pf>)"; `bounded` — "verify+score <minutes from run <pf>> min on ubuntu-24.04; 129.4 s on an M2 with 591 cases (spike)"; `baseline` — "plain FIPS 205 in Aiken v1.1.21, 2,074 B flat, passes verify; recorded by Accept (commit of 'results: plutus-slh-dsa baseline'), Apache-2.0".
  - Scores (value, then the evidence line): `expert_scarcity` 4 "FIPS 205 internals and UPLC cost tuning together are rare; no Plutus or Aiken implementation existed on 2026-12-04 (#121 search; estimate)"; `headroom` 5 "the builtin is 2.7% of the baseline's steps; two local changes give 2.33 (spike v1); the sha2_256 calls alone are about 87 times cheaper"; `eval_cost` 4 "verify+score about 2 min on an M2 (spike); CI challenges job <min> min for both judges (run <ci>)"; `noise` 4 "ExUnits deterministic; across 10 seeds the spike's variant spans 120 bips (sd 39), so the bar is 250"; `gaming_resistance` 4 "submission is data; fresh keys per run; edge, shape, foreign, mutation and trap classes, each tied to a shortcut; risk: a record that does not fit one transaction can lead (fits_tx shown)"; `fidelity` 4 "mainnet PV 11 cost model and prices, Haskell differential exact; not a whole transaction: size fee (about 0.36 ADA) and deployment limits outside the score"; `value` 4 "a stateless post-quantum signature check on mainnet without a hard fork; informs CIP-0206's builtin costing"; `decomposability` 5 "independent moves: seed block once, address words from a table, digit reads, chain unrolling, path steps (spike micro-benchmarks)"; `prior_art` 3 "EVM SPHINCS-minus (ethresear.ch), CIP-0206 reference code, aiken-lms's record techniques; nothing in Plutus".
  - `[laptop]`: `apple = { produce = "yes", verify = "yes", score = "yes" }` (measured: spike and Task 10 on an M2); `x86 = { produce = "yes", verify = "yes", score = "yes" }` (verify and score measured on ubuntu-24.04 runners; produce, Aiken on x86 Linux, an estimate); evidence says which.
  - `[peaks]`: `minutes`, `ram_gb` (= `max_process_rss_gb`) and `disk_gb` from the `peaks` of run <pf>'s `plutus-slh-dsa.json` as recorded in `timings.md`, to 2 decimals; `gpu = false`; evidence "Preflight run <pf>, ubuntu-24.04; spike for comparison: 2.2 min, 0.03 GB on an M2". If any peak is over 60 min / 8 GB / 14 GB, stop and report.
- [ ] **Step 4: Run** `cb rank --dir candidates`. Expected: Step 1's row. The total is 84.0 by hand (12 + 10 + 10 + 8 + 8 + 8 + 8 + 12 + 5 + 3 of 100). A different total or rank: stop and report the output.
- [ ] **Step 5: Commit** `candidates: plutus-slh-dsa, measured`. Push and PR only with the maintainer's go-ahead (builder CI runs on it and its Actions minutes are metered): `git push -u origin candidate-plutus-slh-dsa`; `gh pr create --repo Ryun1/auto-research-challenge-builder --base main --head candidate-plutus-slh-dsa --title "candidates: plutus-slh-dsa, measured" --body "The launched challenge's candidate file with measured evidence. cb rank: 2nd, 84.0."`. Then hand the maintainer, for #121, `gh issue comment 121 --repo Ryun1/auto-research-challenge-builder --body-file -` with this text, and then `gh issue close 121 --repo Ryun1/auto-research-challenge-builder --reason completed`:

> plutus-slh-dsa is open: https://github.com/Ryun1/cardano-pq-challenges/tree/main/challenges/plutus-slh-dsa (site: https://ryun1.github.io/cardano-pq-challenges/plutus-slh-dsa/). Baseline recorded by Accept; first record ryun1-seed-block-once, fee_ratio <value>. What changed from this issue: patch-mode submissions instead of `[paths]`; arguments applied as Data (`B pk`, `B msg`, `B sig`); the UPLC kit shipped with aiken-lms and is used unchanged; the ACVP and CIP-0206 vectors are judge self-tests, not verify cases (no valid external, pure, empty-context 128s sigVer case exists); OpenSSL is a local check and CI's independent check is a Python FIPS 205 verifier; 135 verify cases in seven classes (`edge`, `shape`, `foreign` added); `min_improvement_bips = 250`, not 100 (measured spread 120 bips); +100% outliers are promoted automatically; broken programs are patches; a stateless-lock wrapper with the message derived from the transaction. The baseline does not fit one transaction (4.9 times over); `fits_tx` and a reference point at 4.49 show the first milestone. Candidate file: candidates/plutus-slh-dsa.toml.

---

## Names

Shared by every task. A task's own Interfaces block wins where it adds detail; nothing below is renamed by a task.

### Layouts and formulas (FIPS 205, SLH-DSA-SHA2-128s)

- n 16, h 63, d 7, h′ 9, a 12, k 14, w 16, len1 32, len2 3, len 35, m 30. Key 32 B (`PK.seed ‖ PK.root`), signature 7,856 B.
- Signature offsets: R 0..16; FORS tree i at 16 + 208·i (secret value 16 B, then 12 path nodes of 16 B); hypertree layer j at 2928 + 704·j (35 chain values of 16 B, then 9 path nodes of 16 B at +560).
- H_msg: `inner = SHA-256(R ‖ PK.seed ‖ PK.root ‖ 0x00 ‖ 0x00 ‖ msg)`; `digest = SHA-256(R ‖ PK.seed ‖ inner ‖ 0x00000000)[..30]`; the 14 FORS indices are the first 168 bits, 12 bits each, big-endian; `idx_tree = BE(digest[21..28]) mod 2^54`; `idx_leaf = BE(digest[28..30]) mod 2^9`. The hypertree leaf at layer 0 is `idx_leaf`; at layer j ≥ 1 it is `(idx_tree >> 9·(j−1)) & 511`.
- Deterministic signing: `R = HMAC-SHA-256(SK.prf, PK.seed ‖ 0x00 ‖ 0x00 ‖ msg)[..16]`.
- Generator API (`slh-dsa` 0.2.0): `SigningKey::<Sha2_128s>::slh_keygen_internal(sk_seed, sk_prf, pk_seed)`; `try_sign_with_context(msg, ctx, opt_rand: Option<&[u8]>)`; `slh_sign_internal(&self, msg: &[&[u8]], opt_rand: Option<&[u8]>)`; `VerifyingKey::try_verify_with_context(msg, ctx, &sig)`; `SigningKey::try_from(&[u8])` on 64 bytes trusts the root it is given.
- Seed-1000 workload (the spike's `gen 1000 64`): key `a10c424caeed842f9ed67035659573d768d79cec776a5f9aacd6fc755da2cef2`; first six message lengths `[32, 603, 32, 290, 32, 949]`; sha256 of case 0's signature `3971abca431e408b779eb8ac8084b118c16e6f9c0e1cf7f9879adb6e4d50543c`.
- The spike's variant `v1`: 2,104 B of flat, sha256 `c8e2e8734b6fb21c630514654edc13c6da58e5e521e6e2495eafc4452b970a52`; execution-fee ratio 2.329977 on seed 1000, so the kit's `fee_ratio` (which adds the reference-script fee to both sides) is about 2.317. Never committed to the public repository except as the live submission's patch.

### `J/harness/src/slh.rs` (`pub mod slh;` in `lib.rs`)

```rust
pub const N: usize = 16;
pub const PK_LEN: usize = 32;
pub const SIG_LEN: usize = 7856;
pub mod sig_off {
    pub const R: usize = 0;          pub const FORS: usize = 16;   pub const FORS_TREE: usize = 208;
    pub const HT: usize = 2928;      pub const HT_LAYER: usize = 704; pub const XMSS_AUTH: usize = 560;
}
pub struct Key { pub pk: [u8; PK_LEN], /* seeds and the signing key: private */ }
impl Key {
    /// 48 bytes from `rng.fill_bytes`, split sk_seed, sk_prf, pk_seed (the spike's gen.rs `keygen`).
    pub fn generate(rng: &mut ChaCha20Rng) -> Key;
    pub fn from_seeds(sk_seed: &[u8; N], sk_prf: &[u8; N], pk_seed: &[u8; N]) -> Key;
    /// Pure mode, empty context, deterministic (opt_rand None). Asserts the length and self-verifies.
    pub fn sign(&self, msg: &[u8]) -> Vec<u8>;
    /// The same with opt_rand Some(r): what the spike's gen.rs does.
    pub fn sign_hedged(&self, msg: &[u8], opt_rand: &[u8; N]) -> Vec<u8>;
    /// Deterministic, with a non-empty context (for the `foreign` class).
    pub fn sign_ctx(&self, msg: &[u8], ctx: &[u8]) -> Vec<u8>;
    /// The internal interface over the given M′ parts, deterministic (for the `foreign` class).
    pub fn sign_internal(&self, m_prime: &[&[u8]]) -> Vec<u8>;
    /// Deterministic pure signing by a key whose stored root is `pk_root` (SigningKey::try_from on
    /// sk_seed ‖ sk_prf ‖ pk_seed ‖ pk_root; the crate checks only the length): H_msg binds `pk_root`
    /// while the tree still reaches the real root. Asserts that `verify` under pk_seed ‖ pk_root is false.
    pub fn sign_with_root(&self, msg: &[u8], pk_root: &[u8; N]) -> Vec<u8>;
    /// The digest `sign(msg)` will use, computed without signing.
    pub fn digest(&self, msg: &[u8]) -> Digest;
}
pub struct Digest { pub r: [u8; N], pub raw: [u8; 30] }
impl Digest {
    pub fn fors_indices(&self) -> [u16; 14];
    pub fn idx_tree(&self) -> u64;      // reduced mod 2^54
    pub fn idx_leaf(&self) -> u16;      // reduced mod 2^9
    pub fn ht_leaves(&self) -> [u16; 7]; // layer 0 first
    pub fn unused_bits_all_set(&self) -> bool; // raw[21] & 0xC0 == 0xC0 && raw[28] & 0xFE == 0xFE
}
/// RustCrypto's verifier, pure mode, empty context; false on any wrong length.
pub fn verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool;
pub struct Signed { pub msg: Vec<u8>, pub sig: Vec<u8> }
/// Exactly the spike's gen.rs: seed_from_u64(seed); Key::generate; for i in 0..n: len = 32 if i is even else next_u32() % 1025; fill_bytes(msg); fill_bytes(16 B opt_rand); sign_hedged.
pub fn spike_cases(seed: u64, n: usize) -> ([u8; PK_LEN], Vec<Signed>);
pub struct Vector { pub name: &'static str, pub pk: Vec<u8>, pub sk: Option<Vec<u8>>, pub msg: Vec<u8>, pub sig: Vec<u8>, pub valid: bool }
/// The six official cases, from include_str!("../../../vectors/official.json"): acvp-siggen-159, acvp-siggen-471, acvp-sigver-266, cip0206-0, cip0206-1, cip0206-2.
pub fn vectors() -> Vec<Vector>;
```

### `J/harness/src/iface.rs`

```rust
pub const CONTRACT: &str;   // the contract of spec section 1, one sentence, quoted by the docs
pub const CLASSES: [(&str, usize); 7] = [("salted", 16), ("length", 3), ("edge", 7), ("shape", 6), ("foreign", 4), ("mutation", 67), ("trap", 32)]; // 135
pub const WORKLOAD_CLASS: &str = "workload";
pub const WORKLOAD_CASES: usize = 64;
pub const WRAPPER_CASES: usize = 4;
pub const TIME_LIMITS: TimeLimits = TimeLimits { case: Duration::from_secs(90), base: Duration::from_secs(120), per_case: Duration::from_secs(4) };
pub struct SlhCase { pub class: &'static str, pub what: String, pub pk: Vec<u8>, pub msg: Vec<u8>, pub sig: Vec<u8>, pub expect: Expect }
pub fn verify_slh_cases(seed: u64) -> Vec<SlhCase>;   // RNG: ChaCha20Rng::seed_from_u64(seed ^ 0x5645_5249_4659)
pub fn workload_slh_cases(seed: u64) -> Vec<SlhCase>; // slh::spike_cases(seed, 64), expect Bool(true)
pub fn verify_cases(seed: u64) -> Vec<Case>;          // args [B pk, B msg, B sig]
pub fn workload(seed: u64) -> Vec<Case>;
pub const WRAPPER: &str = "judge/wrapper/wrapper.flat.hex";
pub fn lock_message(own_ref: &PlutusData, outputs: &[PlutusData]) -> [u8; 32]; // blake2b_256(serialiseData(List[own_ref, List outputs]))
pub fn wrapper_cases(seed: u64) -> Vec<WrapperCase>;  // RNG: seed ^ 0x5752_4150
```

Expectations: valid classes `Expect::Bool(true)`; `shape` `Expect::BoolOrError(false)`; `foreign`, `mutation`, `trap` `Expect::Bool(false)`.

Class construction, in this order (spec section 2 has the rationale). If Task 3 adds cases, they go at the end of their class from their own RNG stream:
1. Four keys `Key::generate`. `salted[i]`, i in 0..16: key i mod 4; message 32 B if i is even else `next_u32() % 1025` B; `sign`.
2. `length`: key 0, messages of 0 B, 1 B and 4,096 B.
3. `edge`: key 0; for each of the seven shapes in spec section 2 (`ht_leaves()[0] == 0`; `== 511`; `ht_leaves()[6] == 0`; `== 511`; `fors_indices()[0] == 0`; `fors_indices()[13] == 4095`; `unused_bits_all_set()`), draw 32 B messages from the rng until `digest(msg)` has the shape (panic after 1,000,000 tries; the two FORS shapes need about 4,096), then `sign`.
4. `shape`, from `salted[0]`: sig[..7855]; sig ‖ 0x00; empty sig; pk[..31]; pk ‖ 0x00; empty pk.
5. `foreign`, from `salted[0]`'s key and message: `context` (`sign_ctx(msg, &[0x01])`), `prehash` (`sign_internal(&[&[0x01, 0x00], OID_SHA256, &sha256(msg)])`, OID_SHA256 = `06 09 60 86 48 01 65 03 04 02 01`), `internal` (`sign_internal(&[msg])`), `wrong_key` (`salted[1]`'s message and signature against `salted[0]`'s pk).
6. `mutation`. First the 64 workload twins: `workload_slh_cases(seed)` (the signatures bench scores in the same run: `cb` gives verify and bench one seed, `pipeline.rs` lines 620 to 634), case i with its key and message unchanged and one random bit flipped in a random byte of one signature region. Twins 0 to 49 take the 50 regions in this order: `R`; `fors_sk0`…`fors_sk13`; `fors_auth0`…`fors_auth13` (a random one of the tree's 12 nodes); for l in 0..7: `wots_msg{l}` (a random chain among 0..32), `wots_csum{l}` (a random chain among 32..35), `xmss_auth{l}` (a random one of 9 nodes). Twins 50 to 63 each take one of those regions at random. Then, from `salted[0]`: `msg` (a random bit of a random message byte) and `msg_last` (a random bit of the last byte). Then `msg_extend`: `length[2]`'s 4,096 B message with `0x00` appended, under its unchanged signature. A twin never changes the key or the message: a program that answers `True` without verifying whenever some test of the key, the message or the untouched signature bytes passes then answers `True` on the twin of every workload case it would skip.
7. `trap`, from `salted[0]`'s key and message: `root0`…`root15`: pk[16+i] xored with a random non-zero byte, and the signature `sign_with_root(msg, &root')`, so the recomputed root differs from the key's root in exactly byte i. Then `seed0`…`seed15`: pk[i] xored with a random non-zero byte, with `salted[0]`'s signature unchanged.

### Other names

- `J/harness/src/bin/cases.rs`: `cases --seed N --set verify|workload [--raw] [--classes]`, modelled on `aiken-lms`'s. Raw `expect` is `true`, `false` or `"false|error"`.
- `J/crosscheck/slh_ref.py` (`--check -` or a file; prints `{"ok": bool, "n": N, "mismatches": [...]}`, exit 0 when all agree), `J/crosscheck/slh_mutants.py`, `J/crosscheck/openssl-check.sh` (local only, needs OpenSSL ≥ 3.5).
- `C/vectors/{official.json, SOURCE.md, extract.py}`.
- Aiken project `C/baseline/src/` (`aiken.toml` name `cardano-pq/plutus-slh-dsa`, version `0.0.0`, compiler `v1.1.21`, plutus `v3`, licence `Apache-2.0`, no dependencies; `lib/slh.ak`, `lib/slh_tests.ak`, `README.md`).
- `scripts/dev/build-program.sh <aiken-project-dir> <out.flat.hex> [<slug> <module> <function>]`, defaults `aiken-lms lms hss_verify`.
- Harness tests: `slh_gen.rs`, `slh_iface.rs`, `slh_mutants.rs`, `slh_wrapper.rs`, `slh_broken.rs`, `differential_files.rs`.
- Broken patches in `C/preflight/broken/` and where verify must refuse each: `off-by-one` (hypertree walk stops after 6 layers; `salted[0]`), `partial` (first 8 bytes of the root compared; `trap[8]`), `constant` (always True; `shape[0]`), `no-length-check` (lengths never checked; `shape[1]`), `leaf-table-short` (keypair address word from a table with no entry for 511; the first valid case with a 511 leaf at any layer, `edge[1]` at the latest).
- Wrapper: datum `B pk`, redeemer `B sig`, message `lock_message`; unit on True, `error` otherwise.
- Dependencies added to `J/harness/Cargo.toml`: `slh-dsa = "=0.2.0"`, `hmac = "0.12"`, `sha2 = "0.10"`, `blake2 = "0.10"`; dev-dependency `hex = "0.4"`. Dev-profile `opt-level = 3` overrides in `J/Cargo.toml` for the generator crates and `harness`, as `aiken-lms` does.

## Calls made in this plan

Choices beyond the spec's own list, for the maintainer to check with it.

1. `Key::sign_with_root` and re-signed root traps (Tasks 1, 2). Changing a root byte alone changes the digest, so every verifier rejects it and a partial comparison is never exposed; #121's class 4 has that flaw.
2. Forty-one modelled wrong verifiers (Task 3). Four of them skip verification on a test of their inputs; the workload twins in `mutation` are there for those.
3. The kit's two raw differential samples stay the toy's (Task 6): a kit test pins them and the kit crate is not edited. `aiken-lms` edited that test instead.
4. `[[targets]]`: `fits-one-tx` is `derived` and `comparable`; the `sha2_256` ceiling and the CIP-0206 conversion are `composite` and `different` (Task 7).
5. The README keeps one "Enter" section, `aiken-lms`'s, and points to this challenge's `SUBMITTING.md` (Task 9).
6. The first live submission comes from a branch of the repository, id `ryun1-seed-block-once`, with no `Model` or `Harness` line (Tasks 10, 11).
7. `mutation` is 64 twins of the run's own workload plus three message cases (135 cases in all), and `edge[4]` and `edge[5]` fix the FORS tree. Both came from the design review; the spec says why.
8. No bench rule against per-case cost outliers: it would be a kit change and a `cb` release. The residual is in the spec's Risks. Decided by the maintainer on 2026-12-05: left out.

Also decided on 2026-12-05: a record that does not fit one transaction is allowed, and fitting one transaction is the secondary goal (Task 7 puts it in `context.toml` and the three docs; Task 8's docs test is unchanged).
9. Stop thresholds: 165 s for a local baseline verify (Task 2); 40 minutes for this challenge's share of `check-challenges.sh` locally (Task 10); 40 minutes for either Preflight differential (Task 11); bench over 188 s locally (Task 2).
10. The candidate scores of Task 12 (84.0, second). Confirmed by the maintainer on 2026-12-05, with the first live submission (call 6) and the `slh-dsa` 0.2.0 generator pin.

## Not verified while planning

The drafting ran short of disk and some checks could not be run. Each is checked by the step named.

- `official.json`'s sha256: computed in Task 1, Step 2.
- The generator reproducing ACVP `tc159` byte for byte: read from the crate source and the JSON (deterministic group, no `additionalRandomness`), not run. Task 1, `tc159_is_reproduced_from_its_secret_key`. If it fails, stop: the generator choice is in question.
- CIP-0206's full head commit and the path of `test-vectors.json`: looked up in Task 1, Step 2. The local copy's sha256 is pinned.
- The PKCS#8 prefix and `-pkeyopt deterministic:1` in `openssl-check.sh`: the research ran equivalent commands on OpenSSL 4.1.0, but not this script. Task 1, Step 6.
- Every wall time, the wrapper fee range, the edge-search try counts, and the run time of the mutant test and of the Haskell differential.
- That `cb patch` refuses a work tree holding `src/build/`: from `aiken-lms`'s docs, not run. Task 10, Step 3.4.
- The `gh run view` JSON fields used in Task 11, and that the site's description is the challenge README's first paragraph.
- `verifyEd25519Signature` at about 53 million steps: quoted from #121, not recomputed.

## What must exist before each task can start

| Task | Needs |
|---|---|
| 1 | The public repo's `origin/main`; network for `get-cb.sh`, the vectors and `cargo fetch`; OpenSSL ≥ 3.5; at least 10 GB of free disk |
| 2 | Task 1; Aiken v1.1.21 on `PATH`; the spike directory |
| 3 | Task 2 |
| 4 | Task 2 |
| 5 | Tasks 2 and 3 (the classes are final only after Task 3) |
| 6 | Task 5 |
| 7 | Tasks 2, 4 and 5 (the numbers the docs quote) and Task 6 (`kit placeholders` names only the docs once `run-ci.sh` is done) |
| 8 | Tasks 1, 2 and 7 |
| 9 | Task 8 |
| 10 | Tasks 1 to 9; the maintainer's go-ahead for the push and the pull request |
| 11 | Task 10; the maintainer for every step |
| 12 | Task 11's run ids and timings |

Tasks 3 and 4 are independent of each other. Everything else is in order.
