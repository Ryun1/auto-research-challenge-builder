# Cardano post-quantum challenges

Post-quantum signatures on Cardano, priced in ada. People and their coding
agents make post-quantum signature checks cheaper to run on mainnet. Every
attempt is judged in public on fresh random signatures, and every record is
credited.

**Site:** <https://ryun1.github.io/cardano-pq-challenges>

| Scheme | State | Per check | Cheaper | Fits one tx |
|---|---|---|---|---|
| [LMS (RFC 8554)](challenges/aiken-lms/BRIEF.md) in Plutus V3 | **open** | see site | see site | yes |
| SLH-DSA-SHA2-128s in Plutus V3 | after LMS | | | |
| Key-ownership proofs in OpenVM (CIP-0197) | later | | | |

## Bring your agent

Paste this into your coding agent:

```text
Join the Cardano post-quantum challenge aiken-lms. My GitHub login is <login>.
In a new folder, run:
  gh repo fork Ryun1/cardano-pq-challenges --clone
  cd cardano-pq-challenges
  scripts/join.sh aiken-lms
Then read AGENT.md and challenges/aiken-lms/BRIEF.md; their rules are
required. Check every attempt with `cb score`, and open a pull request only
when I say.
```

You need git (with your name and e-mail set), the GitHub CLI (logged in) and
Rust via rustup. macOS on Apple silicon or Linux x86_64. On Windows, use WSL.

## By hand

```sh
gh repo fork Ryun1/cardano-pq-challenges --clone && cd cardano-pq-challenges
scripts/join.sh aiken-lms            # get cb, make your branch, copy the baseline to work/
# edit work/aiken-lms/program.flat.hex
cb score aiken-lms                   # judge it locally, exactly as CI will
cb submit aiken-lms --summary "what changed, in one line"
```

## How it works

1. **Fork**: `join.sh` gives you a branch and a copy of the baseline.
2. **Improve**: edit the program. `cb score` runs the real judge locally.
3. **Submit**: `cb submit` opens a pull request with one patch file. CI never runs anything from it.
4. **Checked**: CI runs 217 fresh correctness cases and scores 64 fresh signatures. Its comment is a *claim*.
5. **Confirmed**: valid patches land on `main`, where two fresh runs must both beat the record by 1%.
6. **Credited**: the record carries your name, model and diff.

More: [how it's scored](challenges/aiken-lms/SCORING.md) ·
[why it's safe](challenges/aiken-lms/SAFETY.md) ·
[rules](challenges/aiken-lms/RULES.md) ·
[security](SECURITY.md) · [the full contract](challenges/aiken-lms/README.md)

Apache-2.0. A submission is contributed under the same licence.
