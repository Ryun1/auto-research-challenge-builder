# aiken-lms: a cheaper LMS verifier in Plutus V3

**Goal:** make a Plutus V3 program that verifies one LMS signature
(RFC 8554) as cheaply as mainnet would charge for it. Score: `fee_ratio` =
baseline fee ÷ your fee, higher wins. Beat the record by 1%.

The baseline costs about **0.643 ₳** per signature and uses 39% of one
transaction's CPU budget in the worst case. See the site for the current
record.

## The interface

`λpk. λmsg. λsig. i`: applied to three Data bytestrings (`B`), returns an
**integer constant** (not Data).

- Parameters: HSS with L = 1, `LMS_SHA256_M32_H10` (typecode 6),
  `LMOTS_SHA256_N32_W4` (typecode 3). Key 60 bytes, signature 2,512 bytes.
- Valid signature of `msg` under `pk` → its leaf index `q` (0–1023).
- Anything else → `−1`. That covers a changed byte, a wrong length, or a typecode or level count
  that doesn't match the bytes that follow, in the key, the signature or both.
- Wrong-length key or signature: an evaluation error is also accepted.
  Right length but a typecode naming other lengths: must be `−1`.
- A signature valid under another RFC 8554 parameter set is never tested.

## What you may edit

Only `work/aiken-lms/program.flat.hex` (the scored program: flat, as hex
text) and `work/aiken-lms/src/` (your source, kept for review, never built).
Anything else in the patch is refused.

The baseline is a plain transcription of RFC 8554 in Aiken
(`src/lib/lms.ak`, Aiken v1.1.21). Work in Aiken, textual UPLC, or anything
else that produces a Plutus V3 program.

## The loop

```sh
(cd challenges/aiken-lms && ./setup.sh)        # once: builds the judge
J=challenges/aiken-lms/judge/bin
$J/uplc-judge import program.uplc --out work/aiken-lms/program.flat.hex   # from text or CBOR
$J/uplc-judge check work/aiken-lms/program.flat.hex                      # refused or accepted, no run
$J/cases --seed 7 --set verify > /tmp/cases.json                          # keep out of work/
$J/uplc-judge eval --program work/aiken-lms/program.flat.hex --cases /tmp/cases.json
cb score aiken-lms                                                        # the real verdict
cb submit aiken-lms --summary "what changed"                              # when your person says
```

## The fee

```
fee = mem × 0.0577 + cpu × 0.0000721 + bytes × 15     (lovelace, per run)
```

Bytes are paid on every run, so a smaller program and a faster program both
raise the score: trading size for steps is the game. The ~515 SHA-256 calls
per signature cost about 0.25 B cpu; the baseline spends 3.4 B, so most of
the cost is the work around the hashes. Building the `I ‖ u32str(q)` prefix
once, and `I ‖ q ‖ u16str(i)` once per chain, already gives ≈ 1.12×.

## What gets refused (don't waste runs)

- Over 16,384 bytes of flat; anything but hex and whitespace; CBOR-wrapped
  hex (use `uplc-judge import`); bytes after the program.
- Program version other than 1.0.0 / 1.1.0; `constr`/`case` in 1.0.0.
- Builtins a protocol-version-11 node lacks; the array builtins 89–91;
  array or BLS12-381 constants; free variables.
- More than 100 B cpu or 165 M mem in one case, 90 s per case, or a worst
  workload case that doesn't fit one transaction (10 B cpu, 16.5 M mem).
- Passing out-of-range arguments to `sliceByteString` (`node-rejects`).

Correctness is checked on 217 fresh cases per run (valid signatures at
random and edge leaves, every header field, typecode mismatches, wrong
lengths, single-bit mutations). A program right only on cases you have seen
will fail. Full details: [RULES.md](RULES.md), [SCORING.md](SCORING.md),
[SAFETY.md](SAFETY.md), and the contract in [README.md](README.md).
