# UPLC kit

## Setup cost (measured)

`setup.sh` builds the frozen judge (`judge/`, on `uplc =1.1.24` from the
committed `Cargo.lock`) once per judge source hash into
`${CB_UPLC_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cb-uplc-judge}/<key>/bin/`
and copies `uplc-judge`, `verify` and `bench` (mode 755) into `judge/bin/`.
The key is the first 16 hex characters of the sha256 of the sorted per-file
sha256 list of `judge/` (relative paths, excluding `target/` and `bin/`), so
the same judge in any directory hits the same cache entry. The build is
`cargo fetch --locked` followed by `cargo build --locked --offline --release`:
after the fetch, the build needs no network.

Measured on 2026-12-05 on an Apple M2 (8 cores, 16 GiB), macOS 26.6.2,
`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `/bin/bash` 3.2.57, with
`/usr/bin/time -l` and an empty `CB_UPLC_CACHE`:

| Run | Wall | Peak RSS (largest child) | Output |
|---|---|---|---|
| Cold: empty cargo registry (fresh `CARGO_HOME`, 109 crates downloaded) and empty cache | 39.5 s | 595 MiB | `"cached": false, "secs": 39` |
| Cached: same directory, second run | 0.32 s | 37 MiB | `"cached": true, "secs": 0` |

A cold build with the crates already in the cargo registry (judge source
edited, so a new key) took 26 s; two such builds racing on the same key took
53 s each. These are numbers from one developer machine, not from a CI
runner; the `ubuntu-24.04` runner's time has not been measured.

Only the three binaries (about 1.4 MB) are kept per key; the build's
`target/` directory is deleted after the copy.
