# cardano-pq-challenges: repo, patch pipeline and first challenge (design)

Decided 2026-12-04 with the maintainer. Covers steps 1 and 2 of the agreed
order: spike `aiken-lms`, then build the new repo, the patch-submission
pipeline and the UPLC kit, and launch `aiken-lms` (issue #122). The site
rebuild, `plutus-slh-dsa` (#121) and `zkposp-guest-cycles` (#123) each get
their own design afterwards. Where this document differs from #122, this
document wins and says why.

Lines marked **(call)** are choices made while writing this up, not things the
maintainer decided. They are listed again at the end.

## Intent

Three post-quantum Cardano challenges are specified in #121–#123. They are to
be run in the open: anyone can enter from a fork, without being made a
collaborator. The builder repo's pipeline was designed for invited
collaborators pushing branches that edit `candidate/` in place, so it does not
fit. A dedicated public repo, `cardano-pq-challenges`, is the front door.
Participants submit a `.patch` file by PR; a GitHub Actions workflow runs the
evaluator on it.

`aiken-lms` goes first because it is the lowest-risk of the three: about 515
SHA-256 calls should fit well inside one transaction, and a submission is
compiled UPLC that the evaluator only interprets, so no participant code is
ever built or executed as native code.

## Goals

- A public repo where a stranger can fork, produce a patch, run the same
  evaluator locally, open a PR and get a score comment, with no maintainer
  action per submission.
- One `cb` engine. The new repo uses it at a pinned version; it is not copied.
- Every attempt kept as data in the repo and reproducible later.
- `aiken-lms` launched (`status = "open"`, baseline recorded) on that pipeline.
- A UPLC kit in the builder that `plutus-slh-dsa` reuses unchanged.

## Non-goals (this step)

- The site redesign. `aiken-lms` launches on today's generated site, pointed at
  the new repo. The hub, standings and people pages are the next design.
- Sign-in, points, medals, signed receipts, or any backend.
- Third-party runners. They are wired when `zkposp-guest-cycles` needs them.
- Moving `ledger-cbor`, `coin-select` or any existing challenge. They stay in
  the builder and keep today's in-place submissions.
- An automated agent that competes.

## Anti-goals

- A fork PR that can change the judge, read a secret, run code in a job that
  holds a secret, or land anything on `main` other than its one patch file.
- A second copy of `cb` that has to be kept in step by hand.
- A patch that silently goes stale because the tree it applies to moved.

## Constraints

- GitHub blocks `pull_request_target` on public repos that have no Actions
  event policy (enforced since 2026-12-02). The new repo needs a policy that
  lists every trigger its workflows use.
- Creating deploy keys, Actions secrets, rulesets and policies is done by the
  maintainer; the plan hands over a script, as before.
- The maintainer merges builder PRs. Claude pushes branches and opens PRs.
- Standard GitHub-hosted runners are free on a public repo; larger runners are
  billed even there. Nothing in this step needs more than `ubuntu-24.04`.
- Aiken v1.1.21 is the local compiler for the baseline; the `uplc` crate must
  match the version that Aiken release uses.

## Decisions (2026-12-04, the maintainer)

| # | Question | Decision |
|---|---|---|
| 1 | Who can submit | Anyone, from a fork. No collaborator invitations. |
| 2 | Where | A new public repo, `cardano-pq-challenges`. |
| 3 | Submission format | A PR that adds a `.patch` file. |
| 4 | First challenge | The easiest of the three: `aiken-lms`. |
| 5 | Evaluator | A GitHub Actions workflow in the new repo scores each PR. |
| 6 | Layout | B below: `cb` pinned from the builder, not copied. |
| 7 | Large jumps | **Promoted automatically.** The builder's "+100% outlier: manual review" policy does not apply in this repo. A result that clears the bar in both Accept runs is the record, whatever its size. `THREAT_MODEL.md` says so, and names the verifier's case classes as the only guard. |
| 8 | Security review (#22) | **Not a blocker for opening.** The repo launches on the automated checks (the gate rules and the malicious-PR suite). #22 stays open as later work. |
| 9 | Third-party runners | Wanted for cost. Not needed yet (see Constraints); wired with `zkposp-guest-cycles`. |

## Approaches

Three layouts for the new repo were considered.

| | What lives in `cardano-pq-challenges` | Trade-off |
|---|---|---|
| A. Self-contained | challenges, patches, results, site and a copy of the `cb` source | one clone does everything; `cb` exists twice and every fix is ported by hand |
| **B. Engine pinned (chosen)** | challenges, patches, results, workflows, site; `cb` installed from the builder at a pinned version | one engine; a judge-engine fix is two steps (release in the builder, bump the pin) |
| C. Thin | only patches and results; challenge definitions stay in the builder | smallest repo; participants work across two repos and the code they patch is elsewhere |

The maintainer chose B: participants get everything in one public repo and the
builder stays the lab for `cb`, kits and candidate evaluations.

## 1. Repo layout

`Ryun1/cardano-pq-challenges`, public, Apache-2.0 **(call: owner and licence)**.

```
README.md                    what this is, the three challenges, how to enter
LICENSE  NOTICE
CONTRIBUTING.md              a submission is licensed Apache-2.0; one patch per PR
cb.pin                       builder tag + sha256 of each release binary
scripts/get-cb.sh            fetch the pinned cb, check its sha256 (CI and laptops)
challenges/aiken-lms/
  challenge.toml  context.toml
  SUBMITTING.md  THREAT_MODEL.md  PROMPT.md
  baseline/                  frozen tree every patch applies to
    program.flat.hex         the scored artifact (hex, wrapped at 80 columns)
    src/                     Aiken project it was compiled from; never built by CI
  reference/program.flat.hex frozen copy of the baseline program: the ratio's denominator
  judge/                     frozen Rust workspace from the UPLC kit (evaluator, generator)
  verifier/run  bench/run    thin entry points into judge/
  vectors/                   RFC 8554 Appendix F, with provenance
  examples/stateful-lock/    frozen Aiken validator (reported, not ranked)
  preflight/broken/          three patches that must fail verify
  submissions/               <id>.patch, landed by the bot, never edited
  results.jsonl              union-merge, as in the builder
.github/workflows/           submission, comment, accept, preflight, site, ci
.github/rulesets/main.json   .github/CODEOWNERS
```

There is no `candidate/` directory. `main` never holds participant work as a
tree, only as patch files.

## 2. The engine: `cb` pinned from the builder

- The builder gains a **Release** workflow: on a `cb-v*` tag it builds `cb` for
  `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`, and attaches the
  binaries and a `SHA256SUMS` file to a GitHub Release. Tag pushes are `push`
  events, already allowed by the builder's event policy 23451.
- `cb.pin` in the new repo names the tag and the expected sha256 per platform.
  `scripts/get-cb.sh` downloads and verifies; every workflow calls it instead
  of `cargo build`. A mismatch fails the job before `cb` runs.
- Bumping the pin is a maintainer PR to the new repo. Because of the
  stale-`base.sha` behaviour of `pull_request_target`, open submission PRs keep
  the old pin until they merge `main`; `SUBMITTING.md` says so.
- `cb` must work in a repo that is not the builder: it already finds
  `challenges/` from the repo root. Anything that assumes the builder's own
  layout (the Cargo workspace, `kits/`, `candidates/`) must fail with a clear
  message, not a panic, when absent.

## 3. Patch submissions (new `cb` mode)

A simple challenge opts in:

```toml
[submissions]
mode            = "patch"            # default "inplace": every existing challenge, unchanged
base            = "baseline"         # tree the patch applies to, under the challenge dir
editable        = ["program.flat.hex", "src/"]   # paths inside `base` a patch may touch
max_patch_bytes = 262144             # the .patch file
max_tree_bytes  = 1048576            # the patched tree
```

In patch mode `[paths]` is not used; a `challenge.toml` with both is refused.
When scoring, the patched tree is placed in the workspace as `candidate/`, so
a judge's `verifier/run` and `bench/run` read `candidate/` in either mode.

### The file

`challenges/<slug>/submissions/<id>.patch`, where `<id>` matches
`[a-z0-9][a-z0-9-]{2,62}` and starts with the PR author's login, lower-cased,
then `-` **(call)**. Example: `ryun1-unrolled-chains.patch`.

The file is a header, a blank line, free-text notes, then a `git diff` whose
paths are relative to `base` (`a/program.flat.hex`, `a/src/...`):

```
Challenge: aiken-lms
Builds-on: baseline
Model: claude-fable-5-2
Harness: claude-code
Summary: unroll the Winternitz chains, build the I‖q prefix once

Longer notes: what was tried, what did not work.

diff --git a/program.flat.hex b/program.flat.hex
...
```

`Challenge` and `Summary` are required. `Builds-on` is `baseline` or the id of
a landed submission; it is a declaration for the lineage view and is never
checked for truth. `Model` and `Harness` are optional. Header values are
length-capped and treated as untrusted text everywhere they are shown.

### Every patch applies to the frozen baseline

Not to the current record **(call)**. A patch therefore never goes stale, any
attempt can be re-run years later from the repo alone, and landing one
submission never invalidates another open PR. The cost is that a patch which
builds on someone's work contains their change too; `Builds-on` carries the
credit. For `aiken-lms` this costs nothing, because the scored file is a
compiled blob that changes wholesale anyway. Revisit for `zkposp-guest-cycles`,
where patches are source and could grow.

### What the gate accepts

`cb gate` (trusted, never runs submission bytes) passes a PR only if:

1. `base..head` adds exactly one file, at `challenges/<slug>/submissions/<id>.patch`
   for a challenge that is `open` and in patch mode. Any other added, changed,
   deleted or renamed path refuses the PR. An existing patch can never be
   modified.
2. The id is well-formed, unused, and prefixed with the author's login
   (`cb gate --actor`).
3. The file is at most `max_patch_bytes`, valid UTF-8, with a well-formed
   header naming this challenge.
4. Every file section in the diff is an add, modify or delete of a regular
   file, mode `100644`, at a canonical path inside `editable`. Refused:
   renames, copies, binary patches, symlinks, gitlinks, mode changes, paths
   with `..` or a leading `/`.
5. The diff applies cleanly to a scratch copy of `base`, and the patched tree
   is at most `max_tree_bytes` with no symlinks.
6. The patched tree differs from `base` and from every landed submission's
   tree (compared by tree hash), so the baseline or a copy of someone else's
   patch cannot be landed as a new entry.

The gate exports the patched tree as data (a tarball, since artifacts drop file
modes) plus `gate.json`. Later jobs never see the patch, only the tree.

### Participant commands

- `cb work <slug> [--from <id>]` copies `base` (or `base` plus a landed patch)
  to a git-ignored `work/<slug>/`.
- `cb patch <slug> --id <name> --summary "..."` writes the patch file from
  `work/<slug>/` with the header filled in, and runs the gate checks locally.
- `cb score <slug> --patch <file>` applies, verifies and scores locally, as CI
  will. `--sandbox` stays Linux-only.

## 4. Pipeline

The builder's research flow (auto-merge on pass, then measure twice on `main`)
is the model; the status logic is the simple-challenge one (a record, a
minimum improvement).

```
fork PR ─▶ Submission (pull_request_target: main's workflow, read-only token, no secrets)
            gate    ubuntu-24.04, trusted: rules above → gate.json + patched tree
            score   challenge's runner: get-cb, setup (trusted), draw the seed,
                    verify + score as nobody with no network → score.json (a claim)
        ─▶ Comment (workflow_run, `results` environment)
            record stage=pr in results.jsonl; post the score comment;
            if verify passed: land the patch file on main, close the PR
main    ─▶ Accept (push that adds a submissions/*.patch)
            two independent sandboxed runs, fresh seeds
            record  promoted | valid_not_promoted | rejected | infra_failed
                    rejected → the patch file is removed from main
```

- **Fork PRs.** `pull_request_target` runs for forks without an approval click
  and with a read-only token. The head is fetched as objects and never checked
  out; only the gate's exported tree reaches the score job.
- **What lands.** Every submission whose PR-stage verify passes lands, whether
  or not it beats the record **(call)**. The repo then holds the full history
  of valid attempts and the lineage between them. Failed verifies are recorded
  in `results.jsonl` (`stage: "pr"`) and the PR stays open for another push.
- **Finding the PR.** The builder's Comment reads the PR from
  `workflow_run.pull_requests`, which GitHub leaves empty for fork PRs, so it
  would skip every submission here. Comment instead resolves the PR through
  the API from the run's head repository, branch and SHA, requires exactly one
  open PR into `main` with that head, and cross-checks it against `gate.json`.
  It never takes the PR number from an artifact. The job condition and the
  concurrency key use the resolved number.
- **How it lands.** The landing steps of `comment.yml` today: re-gate against
  current `main`, commit only the patch file, push with the results deploy
  key, close the PR with a link to the commit. The commit is authored as the contributor's
  GitHub noreply identity so it counts as their contribution **(call)**. The PR
  shows "Closed", not "Merged"; a real merge needs a GitHub App that can bypass
  the ruleset, which is a follow-up.
- **The record.** A `promoted` entry in `results.jsonl` names the submission
  id. Nothing in the tree changes on promotion, so there is no revert step and
  no "merge one at a time" rule.
- **Accept is a drain (call).** Strangers land patches at any time, and a
  concurrency group that cancels a queued run would leave a landed patch with
  no verdict. So Accept does not decide "the push that triggered it". Each
  run, one at a time per challenge and never cancelled, lists the landed
  patches that have no verdict from the two-run stage in `results.jsonl` (that
  stage keeps cb's existing name, `promotion`), and decides
  them in landing order against the record as it then stands. A run that
  finds nothing to do exits. A daily schedule runs the same drain, so a patch
  whose run failed is picked up without a manual dispatch. `infra_failed`
  does not count as a verdict; after three it is left for the maintainer.
- **Paired scoring.** `bench/run` evaluates candidate and `reference/` on the
  same salted workload and reports `fee_ratio`. At Accept the current record's
  tree (`base` plus its patch) is scored on the same sample too. Today's
  `cb score --against-record` finds the record by commit and handles one
  editable path, so this is new code for patch mode, not reuse.
- **Daily cap.** Kept at 10 Submission runs per account per rolling 24 hours,
  owner exempt. Runs are free here; the cap is against flooding.
- **Runners.** Gate, Comment and the recording half of Accept always run on
  GitHub-hosted `ubuntu-24.04`. The score jobs use `[challenge] runner`. A
  third-party runner label may only ever be given to a score job, which holds
  no secret.
- **Preflight** and **CI** are written for the new repo, not copied. The
  builder's CI is cargo fmt, clippy and tests for `cb` itself, and its
  Preflight builds `cb` with cargo and has a macOS leg. Here both fetch `cb`
  with `get-cb.sh` and run on `ubuntu-24.04` only: Preflight runs
  `cb preflight <slug>`; CI lints the workflows and checks that each
  challenge's baseline still verifies and scores.

### Protection (maintainer steps, scripted)

- Actions event policy allowing `pull_request_target`, `pull_request`, `push`,
  `workflow_run`, `schedule`, `workflow_dispatch`.
- Ruleset on `main` as in the builder: PR plus code-owner review, no force
  push, deploy keys may bypass.
- `results` environment restricted to `main`, holding `RESULTS_DEPLOY_KEY`.
- Pages source set to GitHub Actions. The Site workflow publishes with
  `actions/deploy-pages`; no site deploy key and no second repo.
- Third-party actions pinned by commit SHA, as in the builder.
- `scripts/malicious-prs.sh` gains patch-mode cases: a second file in the PR, a
  patch touching a path outside `editable`, a symlink section, a rename, `..`
  in a path, an oversized patch, a modified existing patch, an id without the
  author's login, a duplicate tree, and a PR whose base is not `main`.

## 5. The UPLC kit (`kits/uplc/` in the builder)

Copied into a challenge by `cb new <slug> --family resource --kit uplc`. `cb`
knows only the `rust` kit today, and its resource scaffold writes a
minimise/`count`/`build.sh`/`[paths]` challenge, so the UPLC kit brings its own
`challenge.toml` template (maximise, `fee_ratio`, no build, patch mode). Kits
are compiled into `cb`, so scaffolding into the new repo needs a `cb` release
that contains the kit. Each challenge gets its own frozen copy, so re-pinning a cost
model for one challenge is a deliberate change to that challenge **(call:
copy, not a shared crate)**.

- `judge/eval`: decode a flat-encoded Plutus V3 program from hex, apply
  constant arguments, evaluate with the `uplc` crate under an explicit budget,
  and print `{result, cpu, mem}` per case. Builtins not enabled at protocol
  version 11 error.
- `judge/cost-model/`: the PlutusV3 cost model and execution prices from
  mainnet at PV 11, with the Koios query and date they came from.
- `--differential`: run the same cases through the Haskell `uplc` executable
  (IntersectMBO/plutus at a pinned tag) and require identical budgets. Used at
  preflight only.
- Script size cap, the 10×-the-transaction-limit evaluation cap and the
  `fits_tx` test, shared by verifier and bench.
- `fidelity_wrapper_fee`, measured for every submission **(call)**: the kit
  applies a frozen wrapper term (a V3 validator taking the scored function as
  its first argument) to the candidate and evaluates it against a mock
  `ScriptContext` built by the judge. #122 words this as "for the baseline";
  per submission is what a reader of the leaderboard wants, and #121 needs
  the same mechanism. If the spike shows the mock context is disproportionate
  work, fall back to baseline-only and say so in the challenge docs.
- Skeleton `verifier/run`, `bench/run`, `setup.sh` (builds `judge/` once,
  cached on its `Cargo.lock`), `preflight/broken/` as patches, and the three
  docs.

## 6. `aiken-lms`

Issue #122 is the specification for the interface, the six verifier case
classes, the workload, the metrics, the baseline, the frozen example and the
threat model. Changes from it:

| #122 says | Here | Why |
|---|---|---|
| `[paths] editable = ["candidate/"]` | `[submissions] mode = "patch"`, editable `program.flat.hex` and `src/` | patch submissions |
| `candidate/program.flat.hex` | `baseline/program.flat.hex`, patched | no `candidate/` on `main` |
| `kits/uplc/` shared with #121 | built here, in the builder; #121 reuses it | this challenge is first |
| "No CI runs while iterating" | local first, but CI runs are no longer scarce | public repo |
| `preflight/broken/` as files | as three patches | same mechanism as a submission |
| `cb preflight aiken-lms --local` | `cb preflight aiken-lms` | there is no `--local` flag; the plain command is the local run |

`candidates/aiken-lms.toml` and `cb rank` stay in the builder.

### Spike first (throwaway code, decides the parameters)

Done in a scratch directory before any pipeline work. It answers:

1. Naive Aiken baseline: ExUnits mean and max over 64 signatures, script
   bytes, and whether it fits in one transaction with room to spare.
2. Does the `uplc` crate's budget match the Haskell evaluator exactly on the
   baseline and one variant? If not, the kit's ranked evaluator becomes the
   Haskell `uplc` binary and setup cost is re-measured.
3. Can `hbs-lms` do seeded HSS L=1 `H10/W4` keygen and sign at a chosen index,
   and does it agree with Cisco `hash-sigs`? If not, the generator is a small
   in-repo RFC 8554 signer checked against both.
4. Cross-seed spread of `fee_ratio` for one optimised variant over 10 seeds;
   `min_improvement_bips` is set above it (100 until measured).
5. Which typecodes the RFC 8554 Appendix F cases use, and whether ACVP has LMS
   sigVer vectors for them.
6. Verify and score wall time and peak RAM on a laptop.

The spike's numbers are written into `challenge.toml`, `THREAT_MODEL.md` and
the builder's `candidates/aiken-lms.toml`. If the baseline does not fit in a
transaction, or item 2 or 3 fails with no fallback, stop and come back to the
maintainer before building the pipeline around it.

## 7. What the pipeline records for the site

The site is designed next, but it can only show what is recorded now. Each
`results.jsonl` entry in patch mode carries: submission id, GitHub login and
numeric user id, PR number, stage, status, timestamp, `builds_on`, `model`,
`harness`, `summary`, the patch's blob sha, the metrics of each run, the seeds,
and the record before and after. `cb feed` exposes them per challenge. Notes
stay in the patch file and are linked, not copied.

Until the redesign, the Site workflow publishes today's `cb feed` output to the
new repo's Pages. The steps and the agent prompt already come from
`SUBMITTING.md` and `PROMPT.md`, so those just need writing for patch mode
(fork, `cb work`, `cb patch`, open a PR). Two things in `cb` assume in-place
submissions and must become mode-aware now: the hard-coded lead sentence of
the "How to enter" panel in `assets/site/app.js` ("changes only
challenges/<slug>/<editable>"), and `feed.rs`, which reads `spec.paths`.

## Order of work

1. Spike `aiken-lms` (section 6). Gate: numbers reviewed.
2. Builder: patch mode in `cb` (spec, gate, work/patch/score, record, comment,
   feed), with unit and integration tests and the malicious-patch suite.
3. Builder: `kits/uplc/` and `cb new --kit uplc`.
4. Builder: Release workflow, first `cb-v*` tag.
5. Maintainer: create the repo and run the protection script.
6. New repo: scaffold, workflows, `aiken-lms` from the kit, baseline,
   generator, vectors, broken patches, docs, example validator.
7. `cb preflight aiken-lms` locally, then once on the runner.
8. Record the baseline and set `open`, unannounced. The gate refuses a
   challenge that is not `open` and `cb record` refuses attempts before a
   baseline exists, so the dry run needs both.
9. End-to-end dry run on `aiken-lms` itself, from a second account's fork
   **(call)**: one valid patch, one that beats it, one failing patch, two
   landed close together (the drain), and the malicious-PR suite.
10. Reset: one maintainer commit that empties `submissions/` and
   `results.jsonl`, then re-record the baseline. The dry run stays in git
   history but not in the record. Then announce.

## Left to the builder

- Module layout inside `cb` for patch mode, and how much of the research
  landing code is shared rather than duplicated.
- The diff parser (own code or a crate), as long as the gate rules hold and
  are tested against hostile input.
- The exact `results.jsonl` field names, kept compatible with existing entries.
- Cache keys and job timeouts.
- The wording of `SUBMITTING.md`, `PROMPT.md` and the PR comment.

## Calls made here, for the maintainer to check

1. Repo is `Ryun1/cardano-pq-challenges`, Apache-2.0, and a submission is
   contributed under that licence.
2. Patch ids must start with the author's GitHub login.
3. Patches always apply to the frozen baseline, not the current record.
4. Every verified submission lands on `main`, not only records.
5. Landing closes the PR instead of merging it; the commit is authored as the
   contributor.
6. `cb` is pinned as a release binary with a checksum, not built from source
   in each run.
7. The UPLC kit is copied per challenge.
8. `aiken-lms` launches on today's site; the redesign follows.
9. Accept is a drain with a daily sweep, so no landed patch is left undecided.
10. `fidelity_wrapper_fee` is measured per submission, not only for the
    baseline.
11. The dry run happens on the real repo before it is announced, needs a
    second GitHub account, and is reset afterwards.
