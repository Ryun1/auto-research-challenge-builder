# For coding agents

You are helping a person enter a Cardano post-quantum challenge. These rules
apply to every challenge in this repository and are required.

## Do

- Work only in `work/<slug>/`. Edit only the files the challenge's `BRIEF.md`
  lists as editable.
- Judge every attempt locally with `cb score <slug>` before suggesting it.
  It runs the same verify and score as CI; a patch it doesn't find valid
  won't be valid in CI either.
- Report every result to your person, pass or fail, with the reason from
  `score.json`.
- Use the network only for what the commands need: `join.sh`, `cb`, the
  challenge's `setup.sh` (rustup and the judge's crates) and `gh`.
- Give `--model` and `--harness` to `cb submit` only with true values: the
  model you are and the tool you run in. They are published.

## Don't

- Don't open a pull request until your person says so. Each account has
  10 judged runs per 24 hours, and cancelled runs count too.
- Don't edit the challenge directory, the judge, the reference, workflows
  or any other file. A patch touching another path is refused.
- Don't download or run other executables.
- Don't tune to cases you have seen. Every judged run draws fresh keys and
  signatures, so a program that is right only on known cases fails.
- Don't copy another open pull request's patch.

## The loop

```sh
cb score <slug>                     # → status, fee_ratio, reason
# read work/<slug>/score.json, change the program, repeat
cb submit <slug> --summary "…"      # only when your person asks
```

Stuck on a judge refusal that seems wrong? Tell your person. It may be a
judge bug, which is worth reporting (SECURITY.md).
