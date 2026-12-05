# SPIKE: proposed participant docs structure

Throwaway draft. The aim: a newcomer (or their agent) reads one short page
and is entering within ten minutes, and everything else is one click away
but never in the way.

## Today (aiken-lms)

| File | Words | Read by | Problem |
|---|---|---|---|
| `README.md` (root) | 1,485 | everyone | Half is the judging pipeline; the entry block needs a "what if you pasted it wrong" recovery section |
| `challenges/aiken-lms/README.md` | 6,325 | reviewers | Contract + kit internals + wrapper + layout in one file |
| `SUBMITTING.md` | 2,038 | humans | Repeats the root README's blocks and their recovery steps |
| `PROMPT.md` | 2,062 | agents | Copy of SUBMITTING with agent wording; pasted whole into the site |
| `THREAT_MODEL.md` | 4,024 | reviewers | Good, but it's the only place "why it's safe" is explained |
| `CONTRIBUTING.md`, `SECURITY.md` | ~1,200 | — | Fine |

Three files repeat the same two shell blocks, each with its own recovery
instructions. Most of their length comes from the `ID=yourlogin-short-name`
sentinel and the 9-command `&&` chain.

## Proposed

```
README.md                         ← 1 screen: what, why, the table, "bring your agent", links   (~400 words)
AGENT.md                          ← conduct for any coding agent, all challenges                 (~350)
scripts/join.sh                   ← one command: checks, get cb, branch, cb work                 (new)
challenges/<slug>/
  BRIEF.md                        ← THE page: task, interface, edit scope, loop, fee, refusals    (~700)  replaces PROMPT.md
  RULES.md                        ← ids, limits, refusals in full, rate limit, licence, conduct   (~900)  from SUBMITTING + root README
  SCORING.md                      ← fee, workload, 1% bar, claim → land → confirm, verdicts       (~700)  from root README "How judging works" + SUBMITTING
  SAFETY.md                       ← why a wrong verifier can't win; what CI runs; known limits    (~800)  plain-language front of THREAT_MODEL
  README.md                       ← reference contract, unchanged (reviewers)                     (6,325)
  THREAT_MODEL.md                 ← unchanged (launch review artefact)
  SUBMITTING.md                   ← deleted (BRIEF + RULES cover it)
  PROMPT.md                       ← deleted or a one-line pointer to BRIEF.md (cb site reads it today)
```

Site mapping: home ← root README + site.toml; challenge page ← BRIEF.md;
/scoring ← SCORING.md; /safety ← SAFETY.md; /join ← AGENT.md + join.sh.
One source of truth per page, so `pages.rs` stops cutting paragraphs out of
SUBMITTING.md.

## cb changes this assumes (builder repo, needs a release + cb.pin bump)

1. **`cb submit <slug> --summary …`**: patch + score + "status valid" check + commit + push + `gh pr create`, stopping with a reason at the first failure. If an earlier attempt left a patch file behind, it overwrites it, so the "rm the patch first" recovery step goes away.
   Replaces the 9-command chain and the `grep score.json` step.
2. **`cb work <slug>` makes the branch** when given `--id`, or derives `login-<name>` from `gh api user`.
3. **Absolute costs in `challenges.json`**: baseline `fee`, `cpu_max`, `mem_max`, `bytes` and the tx limits, so the site can show ₳ per check and the budget bars without hard-coding them. (Run metrics already carry cpu_max / mem_max / script_bytes / fits_tx; only the baseline's absolute fee is prose today.)
4. **`[display]` in challenge.toml**: name, full name, parameter set, kind, language, one-line task. The site table needs these; today `title` is null.
5. **Site**: multi-page (`/`, `/<slug>/`, `/scoring/`, `/safety/`, `/people/`, `/join/`) so each page is linkable and readable without JS (noscript fallback today is a link to JSON).

## Open questions for planning

- Is `PROMPT.md` part of the cb kit contract (other challenge repos use it)? If so, rename it upstream, not here.
- Do we want a points/credit scheme beyond "the record"? Both reference sites have one.
