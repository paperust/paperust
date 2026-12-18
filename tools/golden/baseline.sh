#!/bin/sh
# The baseline of a commit: its simulator (tools/golden/build-sim.sh, when missing) and two runs
# of the trace, out/golden/base-COMMIT-1.txt and -2.txt. Lines that differ between the two runs
# (random access codes) are not compared.
# usage: tools/golden/baseline.sh COMMIT
set -e
commit=$1
root=$(cd "$(dirname "$0")/../.." && pwd)
out=$root/out/golden
[ -x "$out/sim-$commit" ] || "$root/tools/golden/build-sim.sh" "$commit"
python3 "$root/tools/golden/golden.py" "$out/sim-$commit" "$out/base-$commit-1.txt" &
python3 "$root/tools/golden/golden.py" "$out/sim-$commit" "$out/base-$commit-2.txt"
wait
