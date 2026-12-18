#!/bin/sh
# Builds the simulator of a commit into out/golden/sim-COMMIT, with every library as it was on
# its `main` branch at the commit's time: the sources go to out/golden/COMMIT/ (this repository
# in paperust/, each library beside it, and the Cargo configuration of tools/siblings), taken
# with `git archive` from this repository and from the sibling checkouts (PAPERUST_SIBLINGS,
# as in the justfile). A directory that is there already is used as it is.
# usage: tools/golden/build-sim.sh COMMIT
set -e
commit=$1
root=$(cd "$(dirname "$0")/../.." && pwd)
siblings=${PAPERUST_SIBLINGS:-$(dirname "$(dirname "$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)")")}
dir=$root/out/golden/$commit
mkdir -p "$dir/.cargo"
cp "$root/tools/siblings/config.toml" "$dir/.cargo/config.toml"
date=$(git -C "$root" log -1 --format=%cI "$commit")
if [ ! -d "$dir/paperust" ]; then
  mkdir "$dir/paperust"
  git -C "$root" archive "$commit" | tar -x -C "$dir/paperust"
fi
for lib in $(sed -n 's/^\(paperust-[a-z]*\) = .*/\1/p' "$root/tools/siblings/config.toml"); do
  [ -d "$dir/$lib" ] && continue
  rev=$(git -C "$siblings/$lib" log -1 --format=%H --before="$date" main)
  mkdir "$dir/$lib"
  git -C "$siblings/$lib" archive "$rev" | tar -x -C "$dir/$lib"
done
# Cargo takes the configuration of the directory it runs in, so the libraries of that time.
cd "$dir/paperust"
cargo build --release -q -p paperust-sim --target-dir "$root/out/golden/target"
cp "$root/out/golden/target/release/paperust-sim" "$root/out/golden/sim-$commit"
echo "$root/out/golden/sim-$commit"
