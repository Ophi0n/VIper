#!/usr/bin/env bash
# Builds rj-arith (AMD rocjitsu, MIT) on its own with the rj_oracle harness, then runs the
# harness on VIper's cases when given them:
#
#   scripts/oracles/rj_arith/build.sh <work dir> [<cases file> <results file>]
#
# For CI Linux (.github/workflows/oracles.yml): it fetches ROCm/rocm-systems at the revision
# docs/viper/nuit/references-isa.md read, only emulation/rocjitsu/{cmake,lib/cpu,lib/arith}.
set -euo pipefail

rev=097bd950cf42bda05ab0b10711c150a1839e9f09
here=$(cd "$(dirname "$0")" && pwd)
work=${1:?usage: build.sh <work dir> [<cases file> <results file>]}
src="$work/rocm-systems"

if [ ! -d "$src/.git" ]; then
  git init -q "$src"
  git -C "$src" remote add origin https://github.com/ROCm/rocm-systems.git
  git -C "$src" sparse-checkout set --no-cone \
    /emulation/rocjitsu/cmake/ /emulation/rocjitsu/lib/cpu/ /emulation/rocjitsu/lib/arith/ \
    /emulation/rocjitsu/LICENSE.md
  git -C "$src" fetch -q --depth 1 --filter=blob:none origin "$rev"
  git -C "$src" checkout -q FETCH_HEAD
fi

cmake -S "$here" -B "$work/build" -DROCJITSU="$src/emulation/rocjitsu" -DCMAKE_BUILD_TYPE=Release
cmake --build "$work/build" --target rj_oracle -j "$(nproc)"

if [ $# -ge 3 ]; then
  "$work/build/rj_oracle" < "$2" > "$3"
fi
