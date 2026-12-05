# Why aiken-lms is safe

Two promises: **a wrong verifier can't take the record**, and **nothing you
submit runs anywhere with secrets.** This page is the plain-language front
of [THREAT_MODEL.md](THREAT_MODEL.md), which has the evidence.

## Can a wrong verifier win?

Not by being right only on cases it has seen. Every run draws a fresh seed
and a fresh key, so there is no fixed test set. Each of the 217 cases
belongs to a class that exists to catch one kind of shortcut:

| Class | Cases | Expects | Catches |
|---|---|---|---|
| `salted` | 16 | q | constants, tables, wrong hashing or tree |
| `index` | 7 | q | edge leaves 0, 1, 1022, 1023; empty and 4 KiB messages |
| `header` | 21 | −1 | reading a field by its low byte, or not at all |
| `range` | 30 | −1 | trusting the signature's parameters; key and signature changed together |
| `shape` | 8 | −1 or error | accepting truncated, extended or empty inputs |
| `mutation` | 87 | −1 | skipping any part of the check (one bit flipped per region) |
| `trap` | 48 | −1 | ignoring the key's root or identifier |

Every expectation is checked against an independent Python reference. As
evidence that the classes bite, six real broken programs must each fail,
and 37 modelled shortcut verifiers must each fail on every seed tried.

## Can a pull request attack CI?

Nothing from your pull request is executed. The judging workflows run
`main`'s copy of the workflows and of `cb`; your patch is applied as data.
The jobs that read it hold no secrets and run the judge as an unprivileged
user with no network. Only the landing job can push, and it re-checks
everything first.

## Where the judge differs from the node

The judge evaluates with the Rust `uplc` crate (1.1.24), not the Haskell
node, plus guards where the two were found to differ. A Haskell
differential checks every promotion. Each known divergence makes the judge
stricter, never laxer. The list is in THREAT_MODEL.md: keep away from
those inputs.

## Known open issues

- **No human review before promotion.** Large jumps are promoted
  automatically; the maintainer reads every promotion afterwards.

## Before you use a result

Records are not audited. LMS is stateful: signing twice at one leaf leaks
the one-time key. The example wrapper validator is a measurement tool, not
a recommended design. Treat a record as a fast starting point for review.

## Report a problem

If you find a wrong verifier that passes, or a judge bug that could change a
verdict, report it privately ([SECURITY.md](../../SECURITY.md)). For anything
else, open an issue.
