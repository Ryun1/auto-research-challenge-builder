# plutus-slh-dsa: SLH-DSA-SHA2-128s verification in Plutus V3 (design)

Written 2026-12-05. The second challenge of `Ryun1/cardano-pq-challenges`,
step 3 of the order agreed in
[2026-12-04-cardano-pq-challenges-design.md](2026-12-04-cardano-pq-challenges-design.md)
("the repo design"): `aiken-lms` is live and the site rebuild is merged (#126).
Issue #121 is the specification for the idea, the metrics and the baseline's
shape. It was written before the repo, the patch pipeline and the UPLC kit
existed, so parts of it are overtaken. Where this document differs from #121,
this document wins and says why.

Nothing here was decided with the maintainer. Every choice that #121 or the
repo design does not already settle is marked **(call)** and listed again at
the end.

## Inputs

- Issue #121 (builder repo).
- The repo design, sections 3 to 7, and its decisions 1 to 9.
- The UPLC kit as released in `cb` 0.2.0 (`kits/uplc/`), and how `aiken-lms`
  filled it in (`challenges/aiken-lms/` at `origin/main` 9830d76 of the public
  repo).
- The spike: `/Users/ryan/auto-research/plutus-slh-dsa-spike/RESULTS.md`
  (measured 2026-12-05).
- Research notes of 2026-12-05, kept beside the spike in `research/`: an
  independent 61-line Python verifier that counts SHA-256 calls, the ACVP
  census script, and the OpenSSL commands that were run.

## Intent

A script that checks a NIST-standard stateless post-quantum signature on
Cardano mainnet today, with no hard fork, and a public measure of what that
costs. `aiken-lms` covers the stateful scheme; this covers the one a wallet
can use without tracking state. The best result also tells CIP-0206 what a
native builtin would save.

## Goals

- `plutus-slh-dsa` open in the public repo on the existing pipeline, with a
  recorded baseline, entered the same way as `aiken-lms` (fork, `cb work`,
  `cb patch`, PR).
- A judge that a wrong but cheaper verifier cannot pass: every case class
  exists to stop a named shortcut, and a set of modelled wrong verifiers
  proves it on eight seeds before launch.
- Two goals for participants, stated in every doc they read. The primary one
  is the ranked score, `fee_ratio`. The secondary one is a program that fits
  one transaction (`fits_tx` true); it is reported on every row and never
  ranked or enforced.
- No change to `uplc-kit`, no new `cb` release, no new repository setting.
- The repo's scripts and docs stop assuming one challenge where a second one
  would be silently skipped.

## Non-goals

- SLH-DSA-SHA2-128f (17,088 B signature, larger than a transaction), any SHAKE
  parameter set, ML-DSA (blocked on SHAKE), pre-hash mode, non-empty contexts.
- Any pipeline feature: a "must fit one transaction" rule tied to the record,
  a per-challenge CI matrix, a multi-challenge rehearsal, a fair Accept drain
  order. Each is noted where it bites and left alone.
- `zkposp-guest-cycles` (#123) and third-party runners.

## What changed since #121 was written

| #121 says | Here | Why |
|---|---|---|
| `[paths] editable = ["candidate/"]` | `[submissions] mode = "patch"`, `base = "baseline"`, editable `program.flat.hex` and `src/` | the repo takes patches; the kit refuses `[paths]` |
| arguments applied as bytestring constants | arguments applied as Data: `B pk`, `B msg`, `B sig`; the program unwraps each with `unBData` | the kit applies every argument as a Data constant, which is also what `aiken export` emits |
| builds the UPLC kit | uses the kit from `cb` 0.2.0 unchanged | the kit shipped with `aiken-lms` |
| case class 1: NIST ACVP `sigVer` vectors for 128s, pure, empty context, valid and invalid | official vectors are self-tests of the judge, not verify cases; the set is two ACVP `sigGen` signatures, one ACVP `sigVer` rejection and the three CIP-0206 cases | no valid ACVP `sigVer` case has that combination (see "Official vectors") |
| generator cross-checked against OpenSSL ≥ 3.5 at preflight | three checks: a stdlib Python verifier in CI, OpenSSL locally, byte-equal signatures against OpenSSL in deterministic mode | `ubuntu-24.04` ships OpenSSL 3.0, which has no SLH-DSA |
| +100% outliers: manual review before promotion | promoted automatically | repo design, decision 7 |
| `preflight/broken/` as programs | as patches | same mechanism as a submission |
| partial-compare traps: flip each `PK.root` byte | the trap re-signs, so one byte of the recomputed root disagrees | a flipped root byte changes the digest, so every verifier rejects it, careless or not |
| `cb preflight plutus-slh-dsa --local`; no CI runs while iterating | `cb preflight plutus-slh-dsa`; CI is free on the public repo | repo design |
| `fidelity_wrapper_fee` from a validator reading (pk, msg, sig) from datum and redeemer | a stateless lock: `pk` in the datum, `sig` in the redeemer, the message derived from the transaction | a message supplied by the spender authorises nothing; `aiken-lms` already derives it |

## 1. The contract

A submission's program is a closed Plutus V3 term (version 1.1.0, flat, hex)
of three arguments:

```
λpk. λmsg. λsig. b
```

- `pk`, `msg`, `sig` are Data bytestrings: `B (PK.seed ‖ PK.root)` (32 B),
  `B msg` (any length), `B sig` (7,856 B).
- `b` is a V3 `bool` constant, not Data.
- `True` exactly when `sig` is a valid SLH-DSA-SHA2-128s signature (FIPS 205,
  final) of `msg` under `pk` in pure mode with an empty context, that is with
  M′ = `0x00 ‖ 0x00 ‖ msg`, the same convention as CIP-0206.
- `False` for anything else of the right lengths. When `pk` is not 32 B or
  `sig` is not 7,856 B the program may return `False` or fail with an
  evaluation error; running out of budget is never an accepted answer.

The contract string lives in `iface::CONTRACT`, as in `aiken-lms`, and the
docs quote it.

## 2. Verify cases

One fresh seed per run (`CB_SEED`), ChaCha20, as in the kit. 135 cases in this
order: the valid classes, then the fixed-shape rejections, then the seed-drawn
ones. Verify stops at the first failing case, so the order fixes what each
broken program reports.

| Class | Cases | Expect | What it is | The shortcut it stops |
|---|---|---|---|---|
| `salted` | 16 | `True` | fresh signatures under 4 fresh keys (case i uses key i mod 4); message 32 B when i is even, uniform 0 to 1,024 B when odd | a constant, a table, a wrong hash, address or tree walk |
| `length` | 3 | `True` | messages of 0 B, 1 B and 4,096 B | message handling that assumes a length |
| `edge` | 7 | `True` | messages searched for so the signature's digest has a chosen shape (below) | index arithmetic or a lookup table wrong at its ends; index fields not masked |
| `shape` | 6 | `False` or error | signature of 7,855 B, 7,857 B and 0 B; key of 31 B, 33 B and 0 B | ignoring trailing bytes; reading a short input as if padded |
| `foreign` | 4 | `False` | a signature made with context `0x01`; a pre-hash (HashSLH-DSA, SHA-256) signature; an internal-interface signature of the raw message; a valid signature checked against another key | a wrong or missing M′ prefix that happens to match; any verifier not bound to the key |
| `mutation` | 67 | `False` | 64 workload twins (below): each signature the same run's bench will score, with one bit flipped in one of its 50 regions (R; each FORS tree's secret value and one node of its path; in each hypertree layer one message chain, one checksum chain and one XMSS path node); then one bit flipped in the message (2); then the 4,096 B message with one byte appended under its old signature (1) | skipping a region; answering `True` without verifying when a cheap test of the inputs passes; hashing only the start of a long message |
| `trap` | 32 | `False` | each of the 16 `PK.root` bytes changed in turn, with the signature re-made so that only that byte of the recomputed root disagrees (below); then each of the 16 `PK.seed` bytes changed in turn | comparing part of the root |

The seven `edge` cases. Signing is deterministic, so the judge can compute a
message's digest (R, then H_msg: one HMAC and two SHA-256 calls) without
signing, and try messages until it has the shape. Each needs about 512 tries,
the two FORS shapes about 4,096.

| # | Digest shape | Why |
|---|---|---|
| 0 | bottom-layer leaf index 0 | first entry of any keypair table |
| 1 | bottom-layer leaf index 511 | last entry |
| 2 | top-layer leaf index 0 (the top 9 used bits of the tree index) | tree index shifts at the high end |
| 3 | top-layer leaf index 511 | the same, all ones |
| 4 | FORS tree 0 has index 0 | the first FORS leaf of all: an address table or a combined index wrong at its low end |
| 5 | FORS tree 13 has index 4,095 | the last FORS leaf of all (address word 57,343) |
| 6 | the 2 unused bits of the tree field and the 7 unused bits of the leaf field all set | a verifier that does not reduce mod 2^54 and mod 2^9 |

The workload twins. `cb` gives verify and bench the same seed in a run, so
verify can build the 64 signatures bench is about to score. Each appears in
`mutation` with its key and message unchanged and one signature bit flipped.
The reason is a shortcut the design review found and the other classes do not
stop: a program that returns `True` at once when some cheap test of its
inputs passes (the first key byte below 85, an odd message length) and
verifies honestly otherwise. Valid cases can never expose it. Before the
twins, every invalid case was built under one key and nearly all on one
message, so such a test missed them on about half of all seeds, while firing
on a third of workload keys and making the score unbounded. With the twins, a
test that fires on a workload signature fires on its twin too, where `True`
is wrong; a test that never fires on the workload saves nothing. What is left
is a test that depends on every signature byte (a hash of the signature below
a threshold): to gain the 2.5% it must fire on 1 input in 40, and then passes
135 cases about 2 times in 100, on each of the three seeds a submission meets
before it is the record (see Risks).

How a root trap is built. #121's version of this class flips a root byte and
keeps the signature. That cannot expose a partial comparison: the root is an
input of the message digest, so the changed key gives a different digest, the
recomputed root is unrelated to the key's, and a verifier that compares only
eight bytes rejects it as surely as one that compares sixteen. Here the judge
signs again with a key whose stored root is the altered one (the generator
crate loads a 64-byte secret key without recomputing its root). The digest
then binds the altered root, the trees are the real ones, and the recomputed
root differs from the key's in exactly the changed byte. A full comparison
returns `False`; a comparison of the first eight bytes returns `True` for
bytes 8 to 15.

Why these classes and not #121's list alone: in SLH-DSA every signature byte
feeds the next hash, so a verifier that accepts valid signatures and skips a
region does not exist in the way it did for LMS typecodes. The realistic wrong
programs are optimised ones: a lookup table for address words that is one
entry short, a mask left out, a length never checked, a comparison shortened.
`edge`, `shape` and `trap` are aimed at those; `mutation` stays as the plain
evidence that every region is bound **(call: 135 cases and these classes;
#121 names five classes and no counts)**.

Evidence that the classes work, required before launch:

- `preflight/broken/`: five real programs, the baseline with one shortcut
  each, as patches. `off-by-one` (the hypertree walk stops one layer early),
  `partial` (the first 8 bytes of the root compared), `constant` (always
  `True`), `no-length-check` (lengths never checked), `leaf-table-short` (the
  keypair word comes from a table with no entry for 511). A harness test pins
  the class in which verify refuses each.
- `judge/crosscheck/slh_mutants.py`: a second Python verifier with one switch
  per shortcut, forty-one of them. A harness test requires every switch to fail
  a case on every seed from 1 to 8; for the four that skip verification on a
  test of their inputs, to fail or to skip nothing in that seed's workload. The `aiken-lms` launch reviews found three rounds of missing
  cases this way; here the model is written before the classes are frozen.

## 3. Workload and score

- Workload: 64 valid signatures under one fresh key, drawn exactly as the
  spike's generator draws them, so the spike's numbers are a test of the
  judge: message 32 B for even cases and uniform 0 to 1,024 B for odd ones,
  signed in hedged mode with the 16-byte randomizer input taken from the seed.
  (The verify classes sign deterministically; between them the judge covers
  both kinds of R.)
- `bench/run` evaluates the candidate and the frozen `reference/` program on
  the same workload and reports `fee_ratio` = reference fee ÷ candidate fee
  (ranked, higher is better). Fee per signature is 0.0577·mem + 0.0000721·cpu
  lovelace plus the kit's reference-script fee, so script size counts.
- Reported, not ranked: `cpu_mean`, `mem_mean`, `cpu_max`, `mem_max`,
  `script_bytes`, `fits_tx`, `fidelity_wrapper_fee`.
- Evaluator, cost model, the 10× evaluation cap (100e9 steps, 165e6 mem) and
  the 16,384 B script cap are the kit's, unchanged.
- `min_improvement_bips = 250` **(call; #121 says 100)**. The spike's
  optimised variant scored between 2.3176 and 2.3297 over seeds 1001 to 1010:
  a range of 120 bips, standard deviation 39. The spread is four times that of
  `aiken-lms` because the reference pays about ten times more per chain step
  than an optimised program, and the number of chain steps varies by
  signature. 250 is twice the range.

### Fitting one transaction

The baseline does not: its worst workload case uses 4.83 times the step
limit and 4.93 times the memory limit. The spike's variant, with a score of
2.33, is still 2.26 times over on memory. So the first target is a program
that fits at all, and the spike's per-step costs suggest it is reachable (an
estimate, not a measurement).

The kit refuses a candidate that does not fit only when the reference does.
Here the reference does not, so a program that does not fit can be scored,
land and hold the record. That is accepted (decided by the maintainer,
2026-12-05), and fitting one transaction is the challenge's secondary goal:
named as such in `context.toml`, the README, `SUBMITTING.md` and `PROMPT.md`,
reached by the first valid submission whose `results.jsonl` row has `fits_tx`
true, and neither ranked nor enforced:

- `fits_tx` is on every row and in every score comment.
- A `[[targets]]` line marks the lowest score a fitting program can have. A
  fitting program's worst case costs at most 16.5e6 mem and 10e9 steps, which
  is 1.673 ADA plus its script fee; against the reference's mean of about
  7.65 ADA that is a score of about 4.49. It is a necessary condition, not a
  sufficient one, and the README says so.
- Enforcing "the record must fit once any program fits" needs a kit change
  and a `cb` release. It is a follow-up if the board shows a need.

Two more `[[targets]]`, both marked `composite` (a combination of published
costs, not a program) and `different`: the fee of the roughly 2,125
`sha2_256` calls alone (about 87, a ceiling for any honest design) and the
cost a CIP-0206 builtin would have at its quoted 0.92 ms, converted at one
step per picosecond, which is a convention and not a costing. #121's Ed25519 and ML-DSA figures go in `context.toml` as prose; a
target has to be a `fee_ratio`.

### Script size

The kit's cap is 16,384 B of flat. A program has to be published as a
reference script before it can be used, and the transaction that publishes it
is itself limited to 16,384 B, so a program above roughly 16,000 B could not
be deployed. The judge's cap stays at the kit's value and the caution goes in
`context.toml` **(call: lowering it means editing the kit's frozen cost-model
file for one challenge)**.

## 4. Generator, vectors and cross-checks

### Generator

RustCrypto `slh-dsa` pinned at `=0.2.0` (released 2026-12-03, Apache-2.0 OR
MIT, MSRV 1.87), parameter set `Sha2_128s`.

- Keys: `SigningKey::slh_keygen_internal(sk_seed, sk_prf, pk_seed)`, each 16 B
  drawn from the judge's ChaCha20 stream in that order. The function is public
  but hidden from the docs ("for KAT validation"); the exact pin and a
  known-answer test cover that.
- Signatures: `try_sign_with_context(msg, &[], None)`: pure mode, empty
  context, deterministic (the randomizer input is `PK.seed`). Deterministic
  signing is what lets the judge predict digests for `edge` and compare bytes
  with OpenSSL.
- Measured on an Apple M2 in release mode: keygen 12 ms, sign 91 ms. A run
  signs about 100 signatures.

### Official vectors

Counted by script over NIST ACVP-Server at commit `c719d09b` (v1.1.0.44,
2026-12-01): the six SLH-DSA-SHA2-128s `sigVer` groups hold 84 cases; the only
one that is external, pure and has an empty context is `tc266`, and it is an
invalid one (modified FORS part). The newer `-tr1` files have no empty-context
case at all. Wycheproof has no SLH-DSA files.

So the vendored set is:

| Source | Cases | Use |
|---|---|---|
| ACVP `SLH-DSA-sigGen-FIPS205` `tc159` (deterministic, 1,143 B message) and `tc471` (hedged, 6,704 B message), both empty context, secret key published | 2 valid | the generator must reproduce `tc159` byte for byte from its key; the baseline must return `True` on both |
| ACVP `SLH-DSA-sigVer-FIPS205` `tc266` | 1 invalid | the baseline must return `False` |
| CIP-0206 `test-vectors.json` at PR head `5e7cbd7e` (47 B message; a 4-byte header stripped from key and signature) | 1 valid, 2 invalid | the baseline must agree |

They are self-tests of the judge (the generator, the Python reference and the
baseline), run by `cargo test`, and are not verify cases **(call)**. A fixed
input adds nothing against a program that can memorise it, and `aiken-lms`
made the same choice for the RFC 8554 vectors. `vectors/SOURCE.md` records
commits, file hashes and the selection script.

### Cross-checks

| Check | Where it runs | What it proves |
|---|---|---|
| `judge/crosscheck/slh_ref.py --check -`: stdlib Python, written from FIPS 205, independent of the Rust crate | harness tests; the Preflight workflow on all 135 verify cases of seed 7 | the expected answer of every case |
| `slh_mutants.py` | harness tests | every modelled shortcut is caught on seeds 1 to 8 |
| `judge/crosscheck/openssl-check.sh` (needs OpenSSL ≥ 3.5) | locally, by the maintainer, before launch | OpenSSL accepts 20 generated signatures, rejects 20 flipped ones, and signs byte-identical signatures from the same keys in deterministic mode |
| Haskell `uplc` 1.65.0.0 differential | Preflight and Accept, on the runner only | the Rust evaluator's budgets are exactly the node's |

## 5. Baseline and reference

An Aiken v1.1.21 project that follows the FIPS 205 algorithms one to one
(`slh_verify`, `fors_pk_from_sig`, `ht_verify`, `xmss_pk_from_sig`,
`wots_pk_from_sig`), 22-byte compressed addresses built with
`integerToByteString`, `PK.seed` padded to 64 B on every call. It is the
spike's program, unchanged. Its compiled form is both `baseline/` and
`reference/`.

Measured by the spike on seed 1000 (64 signatures), with the kit's evaluator
and cost model:

| | Mean | Worst | One transaction allows |
|---|---|---|---|
| Steps | 44,790,228,271 | 48,331,636,986 | 10,000,000,000 |
| Memory | 76,010,554 | 81,275,557 | 16,500,000 |
| Execution fee | 7.615 ADA | 8.174 ADA | |

- 2,074 B of flat. Worst case over 11 seeds: 49.98e9 steps and 83.7e6 mem,
  half of the evaluation cap.
- Correct on 832 valid signatures and 1,054 negatives; OpenSSL, the Rust crate
  and the Python verifier agree with it on every case.
- 2,132 SHA-256 calls per verification on average (1,965 to 2,325). The
  builtin itself is 2.7% of the steps. The rest is glue: about 8M steps per
  call for `integerToByteString` and most of the remainder for Aiken passing
  the address record around as Data.

The baseline is deliberately this naive: it is what #121 asks for, it reads
like the standard, and the judge can still rank it **(call: an alternative is
a baseline that already fits, which would make scores smaller and hide the
first milestone)**.

The spike's variant `v1` (the seed block built once; each WOTS chain builds
its address prefix once and reads the hash-address word from a constant
table) costs 16.16e9 steps and 36.4e6 mem and scores 2.33. It is not
committed to the repo; it is the maintainer's first live submission.

Headroom left for participants, listed in the docs and kept out of the
baseline: build the `PK.seed ‖ 0^48` block once; build address prefixes per
layer and per type once; take address words from a constant table instead of
`integerToByteString` (at least 1.29M steps a call, more than two hash calls);
read digits with `indexByteString`; unroll or dispatch the chains; walk the
signature by offset instead of slicing and re-appending. SHA-256 midstate
reuse is not expressible: `sha2_256` takes whole bytestrings, so every call
pays for the 64-byte seed block again.

A floor for honest designs: a verification makes about 2,125 `sha2_256` calls
(255 fixed, 1,870 expected chain steps, standard deviation 80), which costs
about 1.22e9 steps in the builtin alone.

## 6. The fidelity wrapper

A hand-written V3 spending validator `λf. λctx.`, frozen in `judge/wrapper/`:

- datum `B pk`, redeemer `B sig`;
- `msg = blake2b_256(serialiseData([ownRef, outputs]))`, the rule `aiken-lms`
  uses;
- succeeds when `f datum (bData msg) redeemer` is `True`, fails otherwise.

Four cases per run. `fidelity_wrapper_fee` is reported per submission and not
ranked. It does not include the size fee of the transaction that carries the
signature: inside Data a 7,856 B bytestring is 8,104 B on the wire (64-byte
chunks), about 0.36 ADA at 44 lovelace a byte. `context.toml` says so.

## 7. What changes in the repository around the challenge

The workflows, the gate, scoring, landing and the Accept drain already take
the slug from the PR. These do not:

| File | Today | Change |
|---|---|---|
| `scripts/ci/preflight.sh` | the cross-check step runs `judge/crosscheck/lms_ref.py` and is skipped when that file is absent | run the one `judge/crosscheck/*_ref.py`; none skips as today, two fail |
| `scripts/test/docs.test.sh` | checks `aiken-lms`'s `SUBMITTING.md` and `PROMPT.md` only | checks every challenge's; the README's "Enter" section stays tied to `aiken-lms` as the worked example |
| `scripts/dev/build-program.sh` | builds `lms.hss_verify` with the `aiken-lms` judge | optional slug, module and function arguments; the two-argument form behaves as today |
| `README.md`, `SECURITY.md`, `MAINTAINING.md` | `plutus-slh-dsa` is "upcoming" or absent | listed; the single-challenge notes updated |
| `site.toml` | an `[[upcoming]]` entry for the slug | removed in the PR that sets `open` (a draft is not listed on the site; an open challenge with an upcoming entry is listed once and warned about) |

Left as they are, and said so in `MAINTAINING.md`: `scripts/dev/rehearse.sh`
rehearses `aiken-lms` only; Accept drains challenges in slug order, so this
challenge waits behind `aiken-lms`; CI checks every judge in one 45-minute
job; the daily limit counts runs across challenges **(call)**.

The kit's two raw samples for the Haskell differential stay the toy's: a kit
test pins them and the kit crate is not edited here. `aiken-lms` edited that
test instead **(call)**. The programs and cases the differential compares are
this challenge's.

`aiken-lms`'s judge is frozen and is not touched. Its cross-check file keeps
its name, which is why the preflight script globs rather than renames.

## 8. Time on the runner

Measured on an Apple M2: the Rust evaluator takes about 0.17 s per baseline
case, so the reference dominates a run. Derived from that, and to be measured
with the real harness before launch: verify about 25 s for about 130 full-cost
cases, bench about 25 s, each doubled if the kit's guarded twin run applies
(the program slices bytestrings). The runner is slower.

Three consequences:

- `iface::TIME_LIMITS` is raised for this challenge to 90 s a case and
  120 s + 4 s a case for a run (the kit's default is 60 s + 0.8 s, sized for
  cases far below the evaluation cap; here an honest case sits at half of it)
  **(call)**. The kit allows this in the adapter and asks that the reason be
  documented.
- The kit's memory-cap test asserts that `bench` answers within 60 s; in a
  challenge it first evaluates the reference on the whole workload. This
  challenge's copy of that test gets a 300 s bound **(call)**.
- CI's `challenges` job checks both judges in one job. Its timeout goes from
  45 to 90 minutes **(call)**. The workflow rules test does not allow a
  matrix, and a per-challenge split is not worth a rules change yet.

Signing is not the cost it was feared to be: 0.09 s a signature, about 10 s a
run.

## 9. Launch

As for `aiken-lms`, without the repository set-up, which is already done:

1. A PR to the public repo with the challenge at `status = "draft"` and the
   script and doc changes of section 7. CI: lint, the challenges job, the
   rehearsal.
2. The maintainer merges it.
3. Preflight workflow on the runner for the slug: `cb preflight`, the Haskell
   differential on the baseline at seed 1 and a fresh seed, the Python
   cross-check, Koios. Any budget disagreement stops the launch.
4. Accept workflow with `baseline=plutus-slh-dsa`: two sandboxed runs, then
   the first line of `results.jsonl`.
5. A PR that sets `status = "open"`, moves the README row to "open" and
   removes the `[[upcoming]]` entry. The maintainer merges it; the Site run
   publishes the page.
6. One honest submission from a branch of the repository (the owner cannot
   fork it): the spike's optimised variant, to see a score comment, a landing
   and a verdict **(call: this puts the maintainer's variant on the board as
   the first record, as `ryun1-unrolled-chains` is for `aiken-lms`)**.
7. Builder repo: `candidates/plutus-slh-dsa.toml` with the measured evidence,
   and #121 closed with a pointer to the challenge.

Steps 2 to 5 need the maintainer: merges go through the `main` rulesets, and
the two workflow dispatches write to `main` through the `results` environment.

## Risks

- **A two-day-old generator crate.** `slh-dsa` 0.2.0 is the first non-rc
  release. Mitigation: the exact pin, the `tc159` byte-for-byte test, and
  three independent verifiers (Python, OpenSSL, the baseline itself).
- **The record may not be deployable** if it does not fit one transaction or
  is too large to publish. Both facts are on every row; neither is enforced.
- **Judge time in CI.** One job checks both judges. See section 8.
- **A skip keyed on a hash of the whole input.** The workload twins leave one
  shortcut with a small chance: skip verification when a hash of all three
  arguments falls under a threshold. Worth 2.5% it passes one verify run in
  about 50, and a submission is verified on three seeds (the Submission run
  and Accept's two) before it holds the record, so about 1 in 100,000. A
  general stop is a bench rule in the kit (refuse a candidate whose cheapest
  workload case costs under three quarters of its median; an honest verifier's
  cheapest is above 0.87). That is a kit change and a `cb` release, left out
  here (decided by the maintainer, 2026-12-05).
- **A wrong entry in the middle of a table** (the keypair word for leaf 300,
  say) is caught by chance only: about 7 runs in 10 counting bench, whose 64
  signatures must also verify. The ends are caught every time.
- **Front-running of open PRs** and the unsandboxed Accept differential are
  inherited from the repo, unchanged, and already in `SECURITY.md`.

## Calls made here, for the maintainer to check

1. 135 verify cases in seven classes, with `edge`, `shape` and `foreign` added
   to #121's list, and `mutation` made of twins of the run's own workload.
2. Official vectors are judge self-tests, not verify cases; the set is two
   ACVP `sigGen` signatures, one ACVP rejection and the CIP-0206 cases.
3. The generator is RustCrypto `slh-dsa` `=0.2.0`, signing deterministically.
   Confirmed 2026-12-05.
4. OpenSSL is a local, pre-launch check; CI's independent check is the Python
   verifier.
5. The script cap stays at the kit's 16,384 B.
6. The baseline is the naive one, which is 4.9 times over one transaction; a
   record that does not fit is allowed, shown by `fits_tx` and a target line.
   Decided 2026-12-05: allowed, with fitting one transaction as the secondary
   goal.
7. `min_improvement_bips = 250`, not #121's 100.
8. The wrapper is a stateless lock with the `aiken-lms` message rule.
9. The repo's single-challenge limits that do not silently skip anything are
   documented, not fixed.
10. The first live submission is the maintainer's spike variant. Confirmed
    2026-12-05.
11. Time limits: 120 s + 4 s a case in the adapter, 300 s in the memory-cap
    test, 90 minutes for CI's `challenges` job.
12. Root traps are re-signed; #121's flipped-byte version cannot catch a
    partial comparison.
13. The kit's raw differential samples stay the toy's rather than editing a
    kit test.
14. No bench rule against per-case cost outliers (a kit change); the residual
    is in Risks. Decided 2026-12-05: left out.
