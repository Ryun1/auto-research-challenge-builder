# aiken-lms rules

## Entering

- Anyone with a GitHub account can enter, alone or with a coding agent.
- A submission is **one pull request adding one file**:
  `challenges/aiken-lms/submissions/<id>.patch`.
- `<id>` is your GitHub login in lower case, `-`, and a short name of your
  own (`alice-prefix-once`). It must start with your login and can never be
  reused, even after a rejection.
- The patch changes only `program.flat.hex` and files under `src/`. It must
  apply exactly to the baseline, differ from the baseline and from every
  landed submission, and stay under 256 KiB (patch) / 1 MiB (tree).
- `--model` and `--harness` are optional. If you give them, they must be
  true. They are published with your result.

## Limits

- 10 judged Submission runs per account per 24 hours. Later runs are
  refused, and cancelled runs count.
- Per case: 100 B cpu, 165 M mem, 90 s. Verify: 60 s + 0.8 s per case.
  Scoring: 60 s + 0.8 s per workload case. The judge itself is capped at
  4 GiB; going over it, or crashing the judge, fails the submission.
- The worst workload case must fit one transaction (10 B cpu, 16.5 M mem).

## What the judge refuses

The list in full, with codes, is in [README.md](README.md) and
[BRIEF.md](BRIEF.md) "What gets refused".

## Records

- A record must beat the current one by ≥ 1% in two independent runs on
  `main` ([SCORING.md](SCORING.md)).
- Every valid patch lands on `main` with you as author, record or not.

## Conduct

- Don't copy another participant's open patch.
- Report judge bugs privately ([SECURITY.md](../../SECURITY.md)); don't
  exploit them.
- Submissions are contributed under Apache-2.0.
