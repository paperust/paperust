#!/bin/sh
# Builds the simulator of this checkout, runs the trace into out/golden/head.txt and compares it
# with the baseline of COMMIT (tools/golden/baseline.sh COMMIT first).
# usage: tools/golden/check.sh COMMIT
set -e
commit=$1
root=$(cd "$(dirname "$0")/../.." && pwd)
out=$root/out/golden
cd "$root"
cargo build --release -q -p paperust-sim
cp target/release/paperust-sim "$out/sim-head"
python3 tools/golden/golden.py "$out/sim-head" "$out/head.txt"
python3 tools/golden/compare.py "$out/base-$commit-1.txt" "$out/base-$commit-2.txt" "$out/head.txt"
