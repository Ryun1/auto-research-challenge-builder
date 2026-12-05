# How aiken-lms is scored

One number decides: how much cheaper your verifier is to run on mainnet than
the baseline, on signatures nobody has seen before.

## The fee

For each signature, your program costs what a transaction pays to run it
once from a reference script, at mainnet prices for protocol version 11
(epoch 671, `judge/cost-model/`):

```
fee = mem × 0.0577 + cpu × 0.0000721 + ref_bytes × 15     lovelace
```

`ref_bytes` is the flat size plus 1–3 bytes of CBOR header.

```
fee_ratio = baseline's total fee ÷ your total fee     (higher wins)
```

The baseline costs 643,118 lovelace (≈ 0.643 ₳) per signature on seed 1000:
615,293 to execute and 27,825 for its 1,855 bytes.

## The workload

Each scoring run draws a fresh seed, a fresh key, and 64 valid signatures
at random leaves on random messages. Your fee and the baseline's are
totalled over the same 64. Before scoring, the program must pass all 217
correctness cases ([SAFETY.md](SAFETY.md)).

## The bar

A new record must beat the current one by at least 1%
(`min_improvement_bips = 100`).

## From pull request to record

| Step | Where | What happens | Called |
|---|---|---|---|
| 1 | your PR | Gated (one patch file, editable paths, unused id, under limits), then scored once | a **claim** |
| 2 | your PR | The bot comments the refusal or the score | |
| 3 | `main` | A valid claim is re-gated and committed with you as author; the PR is closed | **lands** |
| 4 | `main` | Two more runs with fresh seeds, plus the Haskell differential | |
| 5 | `main` | Both clear the bar → **promoted**: the record | **record** |

Every valid patch lands, whether or not it beats the record. If a claim
barely clears the bar at the PR, it can miss on `main`, because the
signatures differ. Aim comfortably past it.

## Verdicts

Checked in this order:

- `infra_failed`: a run failed for infrastructure reasons, the differential didn't run or disagreed, or the two runs split on the bar. Accept retries, and after three the maintainer looks.
- `rejected`: a run rejected the patch (e.g. failed verify on a new seed). The patch file is removed and the id can't be reused.
- `promoted`: both runs beat the record by ≥ 1%. It's the record.
- `valid_not_promoted`: valid, not past the record. It stays on `main`, credited.

## Shown, never ranked

- `fidelity_wrapper_fee`: the cost inside an example stateful spending validator (a 210-byte lock). Context only.
- `fits_tx`: whether the worst case fits one transaction.
- `exec_fee_ratio`: the ratio without the size term.
