#!/usr/bin/env bash
# Fetches the pinned card scripts and card database used by the differential harness
# into corpus/ (git-ignored). Idempotent.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/corpus"
fetch() { # name url sha
  local dir="$root/corpus/$1"
  if [ ! -d "$dir/.git" ]; then git init -q "$dir"; git -C "$dir" remote add origin "$2"; fi
  if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null || true)" != "$3" ]; then
    git -C "$dir" fetch -q --depth 1 origin "$3"
    git -C "$dir" checkout -q FETCH_HEAD
  fi
  echo "$1 @ $(git -C "$dir" rev-parse --short HEAD)"
}
fetch CardScripts https://github.com/ProjectIgnis/CardScripts.git 198bfdc9682dc7b3b2c2c06f699fdab0507d2b65
fetch BabelCDB    https://github.com/ProjectIgnis/BabelCDB.git    b560da6c2d0587dabaa0065704acdf534587ee61
