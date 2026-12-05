# Threat model

Required before launch; reviewed in the PR that opens the challenge.
Answer every question. "N/A" needs a reason.

## How could a wrong answer pass the verifier?

- Finite or reusable inputs (is the input set fresh per run? how many?): Fresh. Each verify run has 38 cases: 5 fixed edge cases, 32 salted pairs drawn from `CB_SEED` (ChaCha20, a seed `cb` draws per run and records afterwards), and 1 malformed argument (a bytestring where an integer belongs, which must fail with an evaluation error). The 64 workload cases that `bench` scores are drawn from the same seed by a different stream, and the candidate must be right on every one. A constant program fails the first edge case (it returns 0 where 5 is expected); a partial one that returns `a` also fails it (2). [KIT-TOY]
- Caching or precomputation (can a table or memo pay off without knowing the seed?): No. The salted values range over [−2^62, 2^62); a table keyed on them cannot fit 16,384 bytes, and a program right only on small values fails the salted cases (`a_program_right_only_on_the_fixed_cases_fails_the_salted_ones`). [KIT-TOY]
- Reading the reference, oracle, seed or expected output: Not possible. The submission is data: the judge decodes `candidate/program.flat.hex` and evaluates it with only the case's arguments. A Plutus program has no I/O, so it cannot read files, the seed, the reference or the expected values. The judge never builds, runs or reads `src/`.
- Timing tricks (detecting the benchmark, doing less work when measured): N/A. The score is the execution budget the evaluator counts (cpu and mem units, deterministic for a program and its arguments) and the program's size, not wall time. Verify and bench evaluate the same way, and the program cannot tell which is running.
- Writing the score file directly, or editing anything outside the editable paths: Not possible. A submission is one patch that may touch only `program.flat.hex` and `src/` in the baseline tree; the gate refuses anything else, and the patched tree is scored by the trusted `judge/` built by `setup.sh`. The program runs inside the evaluator and writes nothing.

### What the judge defends against

- Hostile program bytes. The file is parsed as hex (a BOM or any foreign byte is refused with its offset); the flat bytes are capped at 16,384 before decoding; a bounds-checked reading refuses what the node's decoder refuses and terms nested past 32,768 or Data past 16,384 before the `uplc` crate decodes; decoding and evaluation run on a guarded thread with a 1 GiB stack, and a panic there is reported as `judge-fault`, never a crash. `judge/cost-model/NODE_LIMITS.md` lists every rule and its test.
- Time. The evaluation budget (100,000,000,000 cpu, 165,000,000 mem per case) does not bound wall time, so a watchdog stops a case after 90 s, a verify run after 60 s + 0.8 s per case, and each program in bench after 60 s + 0.8 s per workload case, printing one JSON object. A trip while the candidate runs fails the candidate; a trip while the reference runs is infrastructure. `cb` itself stops a run after 3,600 s (as infrastructure), which the judge's limits stay under for verify up to 4,425 cases and bench workloads up to 2,212.
- A missing or unreadable `candidate/program.flat.hex` is the submission's failure (`cannot read candidate/program.flat.hex`, exit 1), not infrastructure.
- Memory: the judge sets no memory limit of its own. Results over 4,096 bytes are kept as digests, and the evaluator's memory is bounded only by the budget and the time limits.
- Text in published JSON. Refusal details and evaluator errors are fixed text and numbers per kind, never text from the program; verify and bench describe a wrong result only by a small integer (at most 100 digits), a boolean, or its kind and size.
- An expected error is matched by its fixed error code against `EVALUATION_ERROR_CODES` (`judge/kit/src/eval.rs`). An evaluator panic (`evaluator-panic`) never counts as an expected error, and neither does running out of budget: the case fails. A result the judge cannot print is still a successful result, shown as fixed text, never an error.
- Declared data is not verified: a patch's `Summary`, `Model`, `Harness` and `Builds-on` are what the submitter wrote. `Builds-on` must name `baseline` or a landed id, but nothing checks that the work really started there.

## Does the benchmark interface match real use?

Partly. The program takes Data arguments, as an on-chain script does (Ruling 7), and is evaluated as Plutus V3 at protocol version 11 with the 350 mainnet cost-model parameters, the mainnet prices and the reference-script fee of 15 lovelace per byte. The toy's interface, two Data integers in and their sum out, is not a validator: a real challenge's script receives a `ScriptContext`. This kit has no wrapper that runs the candidate inside a validator. [KIT-TOY]

## What is the known bound or headroom?

For the toy, `λa b. a + b` (14 bytes) has `fee_ratio` 1.2727253149616768 against the 18-byte baseline; no lower bound is claimed. [KIT-TOY]

## What does a large outlier (+100%) trigger?

Promoted automatically (design decision 7); the verifier's case classes are the only guard.

- Who reviews: nobody before promotion; the maintainer reads the landed patch and its `src/` afterwards. [KIT-TOY]

## Known judge limits

- Run-time node bounds are checked only by the Haskell differential (`judge/differential/`, on Linux x86_64 in GitHub Actions). On mainnet, an integer outside ±2^262143 or a bytestring over 65,536 bytes passed to an arithmetic or bytestring builtin fails; the `uplc` crate has no hook for these bounds, so the judge checks them only on constants and arguments (`judge/cost-model/NODE_LIMITS.md`, "The gap"). Running the differential before a submission is promoted is the job of the challenge repository's workflows, not of this kit.
- The differential compares a result exactly only when it is an integer, bool, unit, bytestring or Data; any other result is "not compared", never agreement.
- The cost model is pinned at protocol version 11, epoch 671 (`judge/cost-model/SOURCE.md`). `check-koios.sh` detects drift; it does not re-pin.
- The judge evaluates with the `uplc` crate 1.1.24, not the node. Builtins the crate cannot run (the array builtins 89–91) and constants it cannot decode (arrays, and BLS12-381 constants of any type, even inside an empty list) are refused when the program is read, though mainnet accepts arrays.

### Known divergences from the node

None of these has been checked against the Haskell evaluator yet; the first CI differential run will.

- `constrData` with a tag of −1 or of 2^64 or more: the pinned evaluator raises `overflow`; the node is believed to succeed.
- `expModInteger` with a base or exponent outside ±2^8191: the pinned evaluator raises `overflow`; the node is believed to succeed.
- `sliceByteString` with a start of ±2^64, e.g. `(program 1.1.0 [[[(builtin sliceByteString) (con integer 18446744073709551616)] (con integer 1)] (con bytestring #0000)])`: the pinned evaluator panics; the node returns an empty bytestring. The judge reports `evaluator-panic` and the case fails.
- `shiftByteString` or `rotateByteString` by ±2^64, e.g. `[[(builtin shiftByteString) (con bytestring #00)] (con integer 18446744073709551616)]`: the pinned evaluator returns an error; this probably matches the node.

Why these are tolerated: in every row the judge is stricter than the node or equal to it, never laxer. `overflow` and `evaluator-panic` are never accepted as an expected error, so a program that hits one of them fails its case even where mainnet would pass it. A candidate avoids all four by keeping tags, bases, exponents, slice starts and shift or rotate amounts inside those ranges.
