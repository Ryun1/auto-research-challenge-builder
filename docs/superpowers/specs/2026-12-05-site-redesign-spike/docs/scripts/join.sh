#!/usr/bin/env bash
# SPIKE draft. Join a challenge from the root of a clone of your fork:
#
#   scripts/join.sh <slug> [short-name]
#
# Checks the tools, fetches the pinned cb (sha256-checked by get-cb.sh),
# makes the branch <login>-<short-name>, and copies the baseline to work/<slug>/.
# Writes .cb/env so later shells can `source .cb/env` to get cb on PATH.
set -euo pipefail

die() { printf 'join.sh: %s\n' "$1" >&2; exit "${2:-1}"; }
[ $# -ge 1 ] || die "usage: scripts/join.sh <slug> [short-name]" 5
slug=$1
short=${2:-attempt-$(date +%m%d-%H%M)}

[ -f cb.pin ] && [ -d "challenges/$slug" ] || die "run this from the root of your clone; no challenge '$slug' here"
command -v git >/dev/null || die "git is missing"
command -v gh >/dev/null || die "the GitHub CLI (gh) is missing: https://cli.github.com"
gh auth status >/dev/null 2>&1 || die "gh is not logged in: run 'gh auth login'"
git config user.name >/dev/null && git config user.email >/dev/null || die "set git user.name and user.email first"
command -v cargo >/dev/null || printf 'join.sh: note: Rust (rustup) is needed for the first cb score\n' >&2

login=$(gh api user --jq .login | tr '[:upper:]' '[:lower:]')
case "$short" in *[!a-z0-9-]*|-*|'') die "short name: use a-z, 0-9 and -" 5 ;; esac
id="$login-$short"

scripts/get-cb.sh >/dev/null
printf 'export PATH="%s/.cb/bin:$PATH"\n' "$PWD" > .cb/env
export PATH="$PWD/.cb/bin:$PATH"

git switch -c "$id" 2>/dev/null || git switch "$id"
cb work "$slug"

cat <<EOF

  joined $slug as $id

  edit    work/$slug/program.flat.hex
  check   cb score $slug
  submit  cb submit $slug --summary "what changed"
  brief   challenges/$slug/BRIEF.md

  in a new shell: source .cb/env
EOF
