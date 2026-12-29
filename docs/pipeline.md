# Pipeline (PLAN.md §4)

The judge always comes from `main`; submission bytes are data until the build.

```
PR ──▶ Submission (pull_request_target, runs main's copy, read-only token, no secrets)
        gate   trusted: which challenge; diff + full head tree (modes, symlinks,
               gitlinks, size cap, Rust token policy); export editable files as data
        score  judge from main + exported files; build offline; draw the seed;
               verify + score as nobody with no network → score.json (a claim)
   ──▶ Comment (workflow_run, main's copy): record stage=pr attempt, post comment
merge ──▶ Promote (push to main): two independent sandboxed runs, fresh seeds
        record  trusted: both runs clear the bar (or both miss)? beats the record?
                (or the mean of the runs does: "How a promotion is decided")
                → promoted | valid_not_promoted | rejected | infra_failed,
                append to results.jsonl; if not promoted, revert the editable
                files to the record's commit
```

Changes from the original plan, with the reasons:

- **Build and scoring use separate trust.** Runners give `runner` passwordless
  sudo, so candidate code must never run as `runner`. The kit forbids build
  scripts and proc macros, so the build doesn't execute submission code. Verify
  and score run under `sudo unshare --net setpriv --reuid=65534` in a
  world-readable scratch copy that `nobody` can't write. `cb` strips
  `ACTIONS_*`/`GITHUB_*`/`*TOKEN*` variables from every command it runs.
- **Non-promoted merges are reverted.** This keeps `main`'s candidate equal to
  the record, so the next PR starts from the best one. A promotion run that
  ends `infra_failed` is first scored once more from scratch (new pool, new
  seed), so one infrastructure failure doesn't revert a merge. A verify the
  judge blames on the infrastructure (`"infra": true`, e.g. the reference
  misbehaving) is `infra_failed`, not `rejected`. A score command that
  prints a JSON object with `error` and without `"infra": true` blames the
  candidate: `rejected`, with the error (one line, at most 2,000 characters)
  as the reason. A score with `"infra": true`, or with no JSON object or no
  metrics, stays `infra_failed`. So, with a judge that reports every
  candidate failure as an `error` object (the UPLC kit's does, even when it
  is killed), a participant cannot turn a failing submission into
  infrastructure failures that are retried; a bench that runs candidate
  code in its own process and dies without printing JSON is still
  `infra_failed`.
- **PR-stage attempts are recorded** (`stage: "pr"`), so `results.jsonl` keeps
  the denominator even for PRs that are never merged.

## How a promotion is decided

`[objective] decision` in `challenge.toml` says how `cb record --stage
promotion` turns its runs into one verdict:

- `"each"` (the default): two runs, each compared with the bar on its own. If
  both clear it the attempt is `promoted`, if both miss it is
  `valid_not_promoted`, and if they split it is `infra_failed`.
- `"pooled"`: 2 to 8 runs, compared with the bar once, on the geometric mean
  of their candidate/record ratios. Runs on different machines measure
  different ratios; here they cannot split. It is for challenges whose score
  depends on the machine, so `cb` refuses it for the `math` and `proof`
  families, and every run must be paired (`cb score --against-record`):
  `cb record` stops with an error, recording nothing, when one is not, or when
  there are fewer than 2 runs or more than 8.

Pooling changes nothing else. A run that is `infra_failed` fails the attempt, a
run that is `rejected` rejects it, runs paired against a record that is no
longer the current one fail it, and so does a ratio that is not a finite number
above zero. A baseline is two runs that must agree, whatever `decision` says.

The mean is compared exactly: runs that all lie on the bar clear it, and one
run that is short of it by the last digit misses it. The reason begins
`candidate/record = <mean> on the same samples`, as for paired runs under
`"each"`. The entry has `"decision": "pooled"`, every run with its own ratio,
and as its `value` the arithmetic mean of the runs' values, as every entry has.

`cb` takes the runs it is given: how many to make is the workflow's choice.
This repository's Promote makes two.

## Recording results

Comment and Promote commit only `results.jsonl` (and, for a revert, the
candidate) and push to `main` with a pull-rebase retry; a push that never lands
fails the job (Comment posts its PR comment first). `.gitattributes` makes
`results.jsonl` a union merge, so appends from concurrent runs both land in
either order. The feeds and status site are not committed here: the Site
workflow builds them from `main` and publishes them to
https://ryun1.github.io/auto-research-challenges/ (feeds at
`feeds/<slug>.json`).

Concurrency, and what is left:

- **Comment** is grouped per PR, so PRs never cancel each other or wait on a
  Promote. Within one PR a third Submission completion while a Comment runs
  cancels the pending one (in practice only cancelled Submission runs arrive
  that fast). Comment reads the record from its checkout; if a promotion lands
  before its push, its PR entry's `status` and `record_before` are against the
  previous record. PR entries never set the record, so only that label is stale.
- **Promote** runs are serialised (`promote` group) because each decides
  against the record the last one left. A third merge while one promotes
  cancels the pending second, which is then never scored or reverted: merge
  one submission at a time and wait for its Promote.
- **Promote's revert** is computed on the `main` it checked out. If another
  merge touched the same candidate files meanwhile, the rebase conflicts and
  the job fails with nothing recorded; if it touched other files, the revert
  lands and leaves a mix. Merging one at a time avoids both.

## Patch submissions

A challenge with a `[submissions]` section instead of `[paths]` takes each
submission as one file, `challenges/<slug>/submissions/<id>.patch`. The
patch always applies to the challenge's frozen `baseline/` (`base` accepts
only `"baseline"`), never to another patch's result: a submission that builds
on another carries the whole change from the baseline. The patched tree is
always written to `candidate/`, which verifier and bench scripts read as in
the in-place mode; `main` has no `candidate/` directory for such a challenge.

```toml
[submissions]
mode = "patch"
base = "baseline"
editable = ["answer"]        # paths relative to baseline/
max_patch_bytes = 262144
max_tree_bytes = 8388608
```

With `[haskell]`, every patch is held to the Haskell source policy: the patched
tree is checked against the baseline wherever a patch becomes a tree (the gate,
landing, preflight's broken patches, `cb patch`, `cb submit`, `cb score`,
`cb work --from` and `cb export`), and a refused patch produces no tree.
`[haskell] src` is relative to `baseline/`. [Haskell source
policy](#haskell-source-policy) says what a patch and the baseline may contain.

Patch mode cannot be combined with `[rust]` or `kit = "rust"`: the patch gate
does not run the Rust source policy on the patched tree, so such a challenge
would build stranger-supplied code with no policy. `Spec` validation refuses the
combination. `cb new <slug> --family resource --kit uplc` scaffolds one (see `kits/uplc/README.md`).

### The file

Header lines (`Key: value`), one blank line, free notes, then the diff from
the first line starting `diff --git `. The file is UTF-8 with no NUL byte.

| Field | Required | Value |
|---|---|---|
| `Challenge` | yes | the challenge's slug |
| `Summary` | yes | 1–120 characters |
| `Builds-on` | no (default `baseline`) | `baseline` or the id of a landed submission |
| `Model` | no | 1–200 characters; `cb patch` notes a value with no capital letter and no space (an API id such as `claude-opus-5-5`) |
| `Harness` | no | 1–200 characters; the same note as `Model` (`claude-code` for `Claude Code`) |

Each key at most once; any other key, an invisible character in a value, or
a missing blank line refuses the file. Invisible means a control character,
a bidi or zero-width format character (U+061C, U+180E, U+200B–U+200F,
U+202A–U+202E, U+2060–U+2069, U+FEFF) or U+2028/U+2029
(`patch::is_invisible`); the refusal names it by code point (`U+202E`),
never by the character itself.

The id is 3–63 characters of `[a-z0-9-]` and starts with the PR author's
lower-cased GitHub login and `-` (`ryun1-unrolled-chains`). An id is used
once: one already landed on `main`, or with a `promotion` entry in
`results.jsonl`, cannot be submitted again, even after its patch was removed.

The diff adds, modifies or deletes regular files (mode `100644`) at canonical
paths inside `editable`. It may not contain renames, copies, binary patches,
mode changes, symlinks, submodules (gitlinks), a path with a `.git`
component, or an added or deleted empty file (diff gives such a file no hunk,
so give it content or leave it out). Hunks apply exactly: no fuzz, no
offsets. `materialise` in `crates/cb/src/patch.rs` is the one parser and
applier: the gate, `cb score`, `cb work --from` and `cb patch` all use it.

Participants:

```sh
cb work <slug> [--from record|<id>] # baseline (or the record, or baseline + a landed patch) → work/<slug>/
# edit work/<slug>/, keep work/ out of git
cb score <slug>                    # score work/<slug>/ as the patch cb patch would write
cb patch <slug> --id <login>-<name> --summary "..."   # → challenges/<slug>/submissions/<id>.patch
cb score <slug> --patch challenges/<slug>/submissions/<id>.patch
```

`cb patch` lists the files the patch carries on stderr (check for stray
`*~` or `.orig` files), then checks the written file with `materialise` and
with the gate's rules 7 and 8 (below) against the `<id>.patch` files in the
working tree's `submissions/`, and deletes it if any refuses it. A file
there that `materialise` refuses is skipped with a note on stderr. With
`--work <dir>` it needs `--builds-on`. `cb score` on a patch-mode challenge
takes one of `--patch`, `--id`, `--baseline` or `--submission`, or none of
them to score `work/<slug>/`: it builds the patch `cb patch` would write from
the work tree (Builds-on from `work/<slug>.from`, the same `max_patch_bytes`
limit), applies it with `materialise` as `--patch` does, writes `--out` and
prints `scored work/<slug>/: <status> <value>×` on stderr. It writes nothing
into `submissions/` and does not run rules 7 and 8. Without `work/<slug>/` it
says to run `cb work <slug>` first.

`cb work --from record` starts from the current record's patch (or the baseline
when the record is the baseline); it is refused when the challenge has no record
or the record's patch changed since it was promoted. `--force` resolves `--from`
first, so a refusal leaves `work/<slug>/` as it was.

```sh
cb export <slug> [--root challenges] [--from record|baseline|<id>] --out <dir>
```

`cb export` writes the tree `--from` names (default `record`) into `<dir>`, which
must not exist or must be empty, and prints one JSON line on stdout:
`{"slug":"…","id":"…","patch_sha":"…"|null}`, where `id` is the submission the
tree is (`baseline` for the baseline) and `patch_sha` is the git blob id of its
patch (null for the baseline). Exit code 0: written. Exit code 1: refused, with
the reason on stderr (no record, unknown id, a record whose patch changed since
it was promoted, a non-empty `<dir>`, an in-place challenge). Patch mode only.

### cb submit

```sh
cb submit <slug> --summary "..." [--model M] [--harness H] [--id <login>-<name>] [--no-pr] [--root challenges]
```

From the edits in `work/<slug>/` to an open PR, run from anywhere inside the
clone: without `--root` it uses `challenges/` at the clone's top level (`git
rev-parse --show-toplevel`); a relative `--root` is relative to the current
directory, as in every other `cb` command. Each step prints `✓ <step>`; the steps, in order:

1. **Branch and id.** It refuses on `main` or `master`. The id is `--id`, or
   else the current branch. It must be a valid id and start with your GitHub
   login, lower-cased (`gh api user --jq .login`; `CB_LOGIN`, when set,
   replaces that call, and the tests use it). The wording is the gate's.
2. **Clean tree.** Uncommitted changes to tracked files (`git status
   --porcelain --untracked-files=no`) are refused, with the files listed.
   `work/` is git-ignored and untracked files are ignored.
3. **Upstream.** The remote is `upstream` if `git remote` lists it (as `gh repo
   fork --clone` sets), otherwise `origin`, fetched with `git fetch <remote>
   main` when needed.
4. **A new attempt.** When `--id` differs from the current branch, it runs
   `git switch -c <id> <remote>/main`. `work/` carries over. If a local branch
   `<id>` already exists it refuses before anything else (`git switch <id>` to
   continue it, or pick another `--id`). Then it deletes
   the old branch's own `submissions/<branch>.patch` if that is uncommitted
   (left by `--no-pr` or a refusal): it would follow as an untracked file and
   refuse the same tree as a duplicate.
5. **Used id.** If `submissions/<id>.patch` is committed, the id is used: it
   says to pass `--id <login>-<new-name>`. An uncommitted one, left by an
   earlier run, is deleted.
6. **Patch.** It writes the patch as `cb patch` does (same checks, Builds-on
   from `work/<slug>.from`). A missing `work/<slug>.from` is refused before
   step 4, as `cb score` refuses it: write `baseline` (or the id the work
   started from) into it.
7. **Score.** It scores the patch as `cb score --patch` does and writes
   `score.json` at the top of the repo. Unless the status is `valid`, it stops
   with the claim's `reason` and leaves the patch uncommitted.
8. **`--no-pr`** stops here and prints `scored <value>×; not submitted
   (--no-pr)`. Agents iterating use it.
9. **One file.** `git diff --name-only <remote>/main...HEAD` plus the new
   patch must be exactly that patch (the gate's rule 1); otherwise it lists
   the other files.
10. **Commit** only that file, as `<slug>: <id>`.
11. **Push** with `git push -u origin <id>`.
12. **PR** with `gh pr create --fill --base main`, plus `--repo <owner>/<name>`
    of `upstream` when that remote exists.

A refusal before the commit commits and pushes nothing. Steps 1 to 3, and
the check that `work/<slug>/` and `work/<slug>.from` exist, run before any
branch switch; a later refusal after step 4's switch leaves you on the new
branch `<id>`, and the error says so and names `git switch <old branch>` to go
back (the old branch is unchanged). After the commit, the error names what is
left to run: `git push -u origin <id>` and the `gh pr create` command, or only
the latter.

### Gate rules

`cb gate` reads the PR head only as git objects and runs nothing from it. The
PR's diff is taken from the merge-base, but a fork can be cut from an old
commit of `main`, so the landed patches are read both at the merge-base and
at the tip the PR targets (`--base`); "landed" below means at either. In
patch mode it passes `base..head` only if:

1. The diff is exactly one added file, `challenges/<slug>/submissions/<id>.patch`.
   Any other added, changed or deleted path refuses the PR, so a landed patch
   can never be modified.
2. The challenge's status is `open`.
3. The id is well-formed and starts with `<actor>-`, where `--actor` is the PR
   author's login. Without `--actor` the ownership check is skipped, so the
   workflows must pass it on every PR-time gate; under GitHub Actions
   (`GITHUB_ACTIONS=true`) a patch-mode gate without `--actor` is refused.
4. The id is not landed on `main` ("already landed on main") and has no
   `promotion` entry in `results.jsonl`.
5. The file is a regular file (`100644`) of at most `max_patch_bytes`,
   checked before its contents are read.
6. The header is well-formed and names this challenge, every path is inside
   `editable`, the diff applies to `baseline/`, the patched tree is at most
   `max_tree_bytes`, and it differs from the baseline. With `[haskell]`, the
   patched tree also passes the Haskell source policy.
7. `Builds-on` is `baseline` or a landed patch.
8. The patched tree differs from every landed patch's tree (compared by tree
   hash), so a copy of someone else's patch cannot land as a new entry, even
   from a fork cut before that patch landed.

On success the gate exports the patched tree to
`<out>/challenges/<slug>/candidate/` and writes `gate.json` with
`"mode": "patch"`, the id, the header, `patch_sha` (the file's blob id) and
`tree`. `cb score --submission <out>` scores it.

The gate's protection against a stale fork (rules 4, 7 and 8 read main's tip) holds only when `--base` is the base branch's **current** tip and the checkout is that same revision, because rule 4 reads `results.jsonl` from the working tree. `pull_request.base.sha` goes stale. So the workflow that lands a patch pulls `main` and re-gates with `--base HEAD` immediately before it commits the patch file. The Accept drain runs in a concurrency group (one run at a time per challenge, never cancelled), so two drains never decide the same patch. Once a patch has landed it is never re-gated: on `main` it is now "already landed", and re-gating it would refuse it.

### Flow

The patch-mode workflows belong to the public challenges repo and are not in
this one yet. They run:

```
fork PR ─▶ Submission: gate --actor <login>, score → score.json (a claim)
        ─▶ Comment: record --stage pr --gate gate.json --pr <n> --by <login>
                    if verify passed: land the patch file on main, close the PR
main    ─▶ Accept (the drain): cb pending; for each id in order:
                    score --id <id> --against-record twice (pooled: 2 to 8 times)
                    record --stage promotion --id <id>
                    rejected → delete the file named by "remove",
                               in the same commit as the results line
```

- **Land on verify.** Every submission whose PR-stage verify passes lands on
  `main`, whether or not it beats the record. A failed verify is recorded
  (`stage: "pr"`) and the PR stays open for another push. Nothing in the tree
  changes on promotion: the record is the latest `promoted` entry, which
  names the id, and `--against-record` rebuilds its tree from the baseline
  and the patch. There is no revert and no "merge one at a time" rule.
- **The drain.** `cb pending <slug>` prints `{"pending": [...], "stuck": [...]}`:
  the landed patches with no `promoted`, `valid_not_promoted` or `rejected`
  entry at stage `promotion`, in landing order (the commit that first added
  each file, from `git log`). A patch with three `infra_failed` entries is
  `stuck`, left for the maintainer. Accept decides `pending` one at a time
  against the record as it then stands, whatever push triggered it. It must
  check out full history (`fetch-depth: 0`): `cb pending` refuses a shallow
  clone, where every patch would look added by one commit.
- **Score claims say what they scored.** In patch mode every claim carries
  `tree` (the tree hash of the candidate tree it scored) and, for `--id` and
  `--baseline`, `submission` (the id, or `"baseline"`). `cb record` refuses
  a `promotion` run whose `submission` is not the `--id`, a `baseline` run
  whose `submission` is not `"baseline"`, and a `pr` run whose `tree` is not
  the gate's `tree`. In-place claims carry neither.
- **The record's patch is the one measured.** `--against-record` rebuilds
  the record from `submissions/<id>.patch` only if the file's blob id equals
  the `patch_sha` on its `promoted` entry (an entry with no `patch_sha` is
  refused too).
- **`cb record` in patch mode** prints `{"entry": ..., "remove": ...}`.
  `remove` is the patch's path when a `promotion` attempt is `rejected`, and
  `null` otherwise; the workflow deletes that file from `main`. It is built
  from `--root`, so with a relative root (the default `challenges`) it is
  relative to the working directory. The drain must commit the results line
  and the deletion of a rejected patch in ONE commit: a deletion pushed
  without its verdict leaves an undecided id whose patch `cb pending` can no
  longer see. At stage `promotion`, `--by`, `--by-id` and `--pr` default to
  the latest `pr` entry with the same id and `patch_sha`.
- **One verdict per patch.** `cb record --stage promotion` refuses an id
  that already has a `promoted`, `valid_not_promoted` or `rejected`
  promotion entry; an earlier `infra_failed` does not count, so the drain
  can try again. `remove` never names a promoted patch.
- **Ownership at stage pr.** `cb record --stage pr --gate gate.json` refuses
  a gate whose id does not start with `<--by>-`.
- **The feed.** In patch mode each board row of `feeds/<slug>.json` also
  carries `submission` and, when the entry has them, `summary`, `builds_on`
  and `pr`.
- **Large jumps** are promoted automatically. A result that clears the bar in
  both runs (pooled: on the mean of its runs) is the record, whatever its
  size; there is no held-for-review status.
- **Fork PRs.** Comment cannot read the PR from `workflow_run.pull_requests`:
  GitHub leaves it empty for PRs from forks. It resolves the PR through the
  API from the run's head repository, branch and SHA (exactly one open PR
  into `main`), checks it against `gate.json`, and never takes the PR number
  from an artifact.
- **Untrusted text.** The header (`Summary`, `Model`, `Harness`,
  `Builds-on`), the notes and the id are written by strangers, wherever they
  are shown. A header value with an invisible character never parses. `cb
  comment` passes text through `pipeline::md` (the summary has invisible
  characters dropped first). `cb record` never records the notes; it
  validates the id (`[a-z0-9][a-z0-9-]{2,62}`) rather than cutting it, and
  cuts `Summary`, `Harness`, `Builds-on` and `Model` to 200 characters with
  invisible characters dropped. The feed and the status site drop invisible
  characters from the text they show. Error messages escape it, and nothing
  passes it to a shell.

## Haskell source policy

A challenge with `[haskell]` holds submissions to an allowlist of pragmas,
extensions, imports and CPP lines, file by file against the baseline. The module
comment of `crates/cb/src/haskellpolicy.rs` lists it. A file that differs from its
baseline may also not contain text that GHC could split into code and comments
differently from the policy:

- Non-ASCII characters in code, except the operators `×` and `⭒`. They are fine in
  comments, strings and character literals, but not right after `--`, and not
  anywhere in a pragma.
- Control characters, except newline, CRLF and tab.
- An operator with `--` in it, such as `-->`, or a `'` right after a number or `#`.
- A pragma with no space before `#-}`, or with `{-`, `-}` or `--` in it (`--` is
  allowed in an `OPTIONS` pragma).
- A character literal that is not closed within the length of an escape.

In a file that turns on `CPP`, also:

- `/*` anywhere, a backslash at the end of a line (so no string gaps), or `%:` at
  the start of one.
- A directive other than `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`,
  `#error` and `#warning`, or any directive inside a comment, string or pragma.
- The name of a well-known macro outside a directive, also in a comment:
  `__LINE__`, `MIN_VERSION_base`, `linux_HOST_OS`, `PROFILING`, ...
- A line that would read differently if one of its names were a macro, such as
  `go' '"'`. Another space or a pair of parentheses usually solves it: `go' ('"')`.
- A line over 300 bytes.

The whole file is checked, not only the changed lines. So a baseline file that
already has one of these cannot be edited, unless the change also removes it. A
CPP file with a line over 300 bytes or an `#include` is such a file. Preflight does
not report them: look at the files you expect entrants to change.

A challenge must not enable `CPP` in a cabal file, where the policy does not see
it: use a `LANGUAGE` pragma in each file that needs it. The comment on `cpp_unsure`
says which `-D` names a build must not define.

## Launching a challenge

1. Set `status = "open"` in `challenge.toml`, and get `cb preflight <slug>` to
   pass on the runner (Preflight workflow).
2. Dispatch **Promote** with `slug` and `baseline=true`. This records the
   baseline, which is the record every attempt must beat.
3. Add ecosystem teams as collaborators. `main` is protected by the ruleset
   in `.github/rulesets/main.json` (see "Protection of main" below).

Before any ecosystem team gets PR access: a human security review
(tracked as its own issue).

## Protection of main

Collaborators on a personal repo always get write access, so `main` is
protected by a ruleset (needs GitHub Pro on a private repo). Its definition is
`.github/rulesets/main.json`; the live copy is under Settings > Rules.

- **Rules:** no deletion, no force push, and changes only through a PR with an
  approving review from a code owner. `.github/CODEOWNERS` makes the
  maintainer the owner of every path, so a collaborator cannot merge on
  another collaborator's approval. A push after the approval dismisses it.
- **Bypass:** the repository admin (the maintainer cannot approve their own
  PRs, so they merge with "bypass rules" or `gh pr merge --admin`) and deploy
  keys.
- **Results commits:** the workflow token cannot bypass a ruleset, so Comment
  and Promote push `results.jsonl` (and Promote's revert) with a write deploy
  key. It is the `RESULTS_DEPLOY_KEY` secret of the `results` environment,
  which only runs on `main` may use. The site key (`SITE_DEPLOY_KEY`,
  environment `site`) is scoped the same way. A repository-level secret would
  be readable by a workflow pushed to any branch. `scripts/setup-deploy-keys.sh`
  creates or rotates both keys.
- **PRs into main only:** Submission and Comment act only on PRs whose base
  is `main`. The jobs check out `pull_request.base.sha` and build `cb` from
  it, so a PR into a collaborator's own branch would run that branch's code as
  the judge, and Comment would record what it uploaded. The gate job also
  compares the base branch name in bash (expressions ignore case) and refuses
  a base commit that is not on `main`, before anything from the checkout runs.
  Check: `scripts/malicious-prs.sh non-main-base`.
- **Commit messages:** a deploy-key push fires push workflows, unlike a
  workflow-token push, so the results commits end in `[skip actions]`.
- **Audit:** `scripts/audit-main.sh` reads GitHub's push log for `main` and
  flags any update that is neither a PR merged by the owner nor a results
  commit made inside a Comment or Promote run.

Not covered: a collaborator's own branch workflow still gets a workflow token
that can write to other branches and post PR comments as `github-actions[bot]`.
The record only moves through `results.jsonl` on `main`, so a score comment
is a claim to check against the Submission run, not proof. A PR whose merge
commit message contains `[skip ci]` or `[skip actions]` would not be promoted:
check the title before merging.

## Actions minutes

The repo is private, so every run is billed (GitHub Pro includes 3,000
minutes a month). Measured on 2026-11-12 for `ledger-cbor`: a push to a
submission PR costs about 13 minutes (score 10, gate, Comment and Site about
1 each), a merge about 50 (two promotion runs of about 20, CI 7, Site), a Warm
rebuild about 40.

- **Daily cap:** the gate job refuses an account's Submission runs beyond
  `DAILY_CAP` (10) in a rolling 24 hours (`.github/scripts/daily-cap.sh`,
  called from `submission.yml`). Every run counts, cancelled and refused ones
  included. The repo owner, who pays for them, is exempt; nobody else is. The
  refusal is a gate refusal, so the PR gets a comment and nothing is built.
- **No CI on candidate-only PRs** (`paths-ignore` in `ci.yml`): CI tests
  nothing of a submission.
- **Site** publishes after Comment, not after Submission as well.

The cap limits scored runs, not minutes. Not covered:

- a capped push still bills its gate job, Comment and Site, about 3 minutes,
  with no limit on how many;
- CI still runs (about 7 minutes) for every push to a PR that touches a
  non-candidate file, into any base branch;
- re-running an old run from the Actions tab (a new attempt of the same run,
  not a new run);
- a collaborator dispatching Preflight, Warm, Promote, Calibrate or Site by
  hand, or pushing a workflow to their own branch.

Only the account budget bounds those. The budget and its alerts (Settings > Billing and licensing > Budgets
and alerts) are the backstop for those. When the minutes run out, GitHub
refuses to start jobs: a job that fails in seconds with no steps has a billing
annotation on its check run.
