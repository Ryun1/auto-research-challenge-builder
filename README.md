# auto-research-challenge-builder

The organiser side of auto-research. It has two jobs:

1. **Evaluate** candidate problems: would this make a good autoresearch
   challenge? Candidates are scored against a versioned rubric (hard gates,
   then weighted 1–5 criteria).
2. **Build and run** simple challenges on GitHub-hosted runners. That covers
   the spec, verifier, baseline, preflight checks, PR-driven scoring, and a
   results feed that auto-research-toolkit reads natively.

A challenge that outgrows GitHub-hosted runners (GPU, large RAM, pinned
hardware) moves to Yukon or a dedicated evaluator. It can still be rated here.

The design and its reasoning are in [PLAN.md](PLAN.md). The other docs are
indexed in [docs/](docs/README.md).

## Layout

| Path | What it is |
|---|---|
| `crates/cb/` | the `cb` CLI (Rust): scaffold, preflight, gate, score, record, feed, rank |
| `candidates/` | one `<slug>.toml` per evaluated problem (internal, never published) |
| `challenges/<slug>/` | one directory per challenge: `challenge.toml`, judge, baseline, editable `candidate/`, `results.jsonl` |
| `kits/rust/` | template written by `cb new --kit rust` (harness, oracle, reference, broken variants) |
| `kits/uplc/` | template written by `cb new --kit uplc`: a patch-mode Plutus (UPLC) challenge with its judge in `judge/` |
| `.claude/skills/` | the `judging-challenge-candidates` skill and research rubric |
| `.github/workflows/` | the submission → comment → promote pipeline, plus CI, preflight, warm, site |
| `scripts/` | owner tooling: deploy-key setup, audit of `main`, malicious-PR suite |
| `docs/` | pipeline, calibration and extraction notes; design specs and plans |

## Challenges

| Slug | Family | Status | Editable |
|---|---|---|---|
| `ledger-cbor` | perf (Haskell) | open | `candidate/` (cardano-ledger packages) |
| `pedersen` | perf (Rust kit) | closed | `candidate/src` |
| `golomb-14` | math | closed | `candidate/ruler.txt` |
| `lean-sum` | proof (Lean) | draft | `candidate/Submission.lean` |
| `sortnet-8` | resource | draft | `candidate/network.txt` |

`challenge.toml` is the source of truth for status and editable paths. Each
challenge has a `SUBMITTING.md` for participants and a `THREAT_MODEL.md`
covering how a wrong answer might pass the verifier. Research challenges also
have a `DIRECTIONS.md`, kept by the maintainer: what has been tried and what is
open. An optional `context.toml` says why the problem matters (the system
around it, how often it runs, what an improvement is worth, sources); it is
published on the site, so write it to be public. `cb new` writes a commented
stub. `[[targets]]` in `challenge.toml` lists outside reference points (another
implementation measured here, or a published figure), each saying how the
number was obtained and whether it is like for like; the site shows them as
context and compares only like-for-like ones with the record.

Results are published at https://ryun1.github.io/auto-research-challenges/,
with a feed per challenge at `feeds/<slug>.json`.

## Getting started

Requires the Rust toolchain pinned in `rust-toolchain.toml`. Scoring perf
challenges needs Valgrind (Linux). On a Mac, use the kit's `bench/run-docker`.

```sh
cargo build --release          # builds target/release/cb
cargo test                     # unit + integration tests
cargo run -- --help            # list subcommands
```

### Common commands

| Command | Does |
|---|---|
| `cb rank` | score every `candidates/*.toml` against the rubric |
| `cb site` | render the candidate ranking to `target/site` (internal: never deploy) |
| `cb import <benchmark.json> --url <repo>` | pre-fill a candidate from a Yukon-style repo |
| `cb new <slug> --family <perf\|resource\|math\|proof> [--kit rust\|uplc]` | scaffold `challenges/<slug>/` |
| `cb preflight <slug>` | launch checks: baseline passes, broken variants fail, noise, determinism, peaks |
| `cb score <slug> --baseline` | build, verify and score the baseline locally |
| `cb score <slug>` | same for the checkout's editable files |
| `cb work <slug> [--from <id>]` | patch mode: copy the baseline (or baseline + a landed patch) to `work/<slug>/` |
| `cb patch <slug> --id <login>-<name> --summary "..."` | patch mode: turn the edits in `work/<slug>/` into `submissions/<id>.patch` |
| `cb score <slug> --patch <file>` | patch mode: apply a patch to the baseline, verify and score it locally |
| `cb submit <slug> --summary "..." [--id <login>-<name>] [--no-pr]` | patch mode: patch `work/<slug>/`, score it, commit only the patch, push and open the PR |
| `cb pending <slug>` | patch mode: landed patches with no verdict yet, in landing order (JSON) |

`gate`, `record`, `comment`, `feed` and `hs-policy` are mainly run by the
workflows. See `cb <command> --help`.

## Evaluating a candidate

1. Start from `cb import` or copy an existing file in `candidates/`.
2. Fill in every gate and score, each with `evidence` (a link or a
   measurement). See [candidates/README.md](candidates/README.md) for the
   format.
3. Run `cb rank` and open a PR.

In Claude Code, the `judging-challenge-candidates` skill walks through this.
Open-ended research candidates go in `candidates/research/<slug>.md` instead
and are judged with the research rubric.

## Building a challenge

1. `cb new <slug> --family perf --kit rust`. For Rust perf challenges the kit
   README ([kits/rust/README.md](kits/rust/README.md)) lists what to replace.
2. Set `challenge.toml`: editable paths, commands (`setup`, `build`,
   `verify`, `score`), objective and minimum improvement. If the score depends
   on the machine, consider `decision = "pooled"`
   ([docs/pipeline.md](docs/pipeline.md), "How a promotion is decided").
3. Write the three broken variants in `preflight/broken/`. Each must fail
   verify.
4. Answer `THREAT_MODEL.md`.
5. `cb preflight <slug>` until it passes, then open a PR with
   `status = "draft"`. Flip it to `open` to launch.

`cb` carries its kits inside the binary (`crates/cb/build.rs` embeds `kits/`
at build time, minus build output), so a released `cb` scaffolds without this
repository. In a git checkout it embeds only files git tracks, skips files
git ignores and build output in a `target/` directory, and refuses to build
while any other untracked file sits under `kits/`: `git add` a new kit file
before building. Each kit scaffold records the `cb` version in `KIT_VERSION`.

### Building a UPLC challenge

`cb new <slug> --family resource --kit uplc` writes a patch-mode challenge
whose submissions are Plutus V3 programs (`program.flat.hex`), scored by
`fee_ratio`: the reference program's mainnet fee over the candidate's on the
same salted workload, the reference-script fee included. `kit = "uplc"` is
accepted only with `[submissions]` (patch mode), the `resource` family and no
build command: a submission is data that the judge evaluates, and nothing
from it is built. `./setup.sh` builds the trusted judge in `judge/`. The kit ships a toy
(the sum of two Data integers); the kit README
([kits/uplc/README.md](kits/uplc/README.md)) lists what to replace, and
`cb preflight` warns (check "kit placeholders") while any file still carries
the toy marker.

## How submissions are scored

A participant opens a PR that touches only a challenge's editable paths.

- **Submission** (`pull_request_target`, running `main`'s workflow) gates the
  diff, exports the editable files as data, then builds, verifies and scores
  them in a sandbox. The result is only a claim.
- **Comment** records a `stage: "pr"` attempt and posts the score on the PR.
- After merge, **Promote** re-scores twice with fresh seeds. A new record is
  appended to `results.jsonl`; anything else is recorded and the candidate
  is reverted to the record.

The judge always comes from `main`, so a PR cannot rewrite its own scoring.
The trust model, concurrency rules and protection of `main` are covered in
[docs/pipeline.md](docs/pipeline.md).

Every workflow run is billed, so the manual workflows (Preflight, Warm,
Calibrate) only run on demand.

## Releases

`cb` is released as prebuilt binaries so other repositories can run it
without building it. To cut a release, merge a PR to `main` that bumps
`version` in `crates/cb/Cargo.toml` (and `Cargo.lock`), then push the tag
`cb-v<version>` on that merged commit: the squash-merge commit on `main`
whose push CI run is green, never a later `[skip actions]` results commit.
The Release workflow
([.github/workflows/release.yml](.github/workflows/release.yml)) refuses a
tag that is not `cb-vX.Y.Z`, does not match the crate version, or is not on
`main`. It also refuses unless every job of the CI workflow (`check` and
`uplc-kit`, where the UPLC kit's own tests and its differential run) passed
on the tagged commit, so tag a commit CI ran on (CI skips a commit that
changes only submissions or results); and it refuses a checkout with any
untracked or ignored file under `kits/` before building. It builds and tests
`cb` on each target and, if the tag still names
the commit it built, creates a GitHub Release
with `cb-x86_64-unknown-linux-gnu`, `cb-aarch64-apple-darwin` and
`SHA256SUMS`. An existing release is never overwritten. To verify a download,
put it beside `SHA256SUMS` and run `sha256sum -c --ignore-missing SHA256SUMS`.
A downloaded binary has no exec bit, so `chmod +x` it after checking its hash.
The Linux binary is built on `ubuntu-24.04` and needs glibc 2.39 or later.
Enable the repository's "immutable releases" setting so that a published
release cannot be edited.
Consumers pin the binary's sha256, not the tag: a tag can be moved or a release
re-made, a pinned hash cannot. The workflow's checks stop mistakes, not a
collaborator, because a tag runs the workflow as it is in the tagged commit;
the repository should therefore have a tag ruleset that restricts who may
create, move or delete `cb-v*` tags.
