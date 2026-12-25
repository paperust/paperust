#!/usr/bin/env bash
# Lowers the alignment of the blocks of `std::sync::mpsc` from 64 to 16 bytes in the sources of
# the standard library, which the firmware compiles itself: see check.sh for why. Run in the
# container of each Xtensa build. Cargo does not notice changed sources of the standard library:
# the `std_align16` flag in firmware/paperust-fw/.cargo/config.toml makes it compile them anew
# where an earlier build has left them compiled; change the flag with this script. To be removed with a toolchain whose compiler uses `movsp`
# (https://github.com/llvm/llvm-project/pull/230735).
set -euo pipefail

file="$(rustc --print sysroot)/lib/rustlib/src/rust/library/std/src/sync/mpmc/utils.rs"
[ "$(grep -c 'repr(align(64))' "$file")" = 1 ] || { echo "stackalign: $file is not as expected" >&2; exit 1; }
sed -i 's/repr(align(64))/repr(align(16))/' "$file"
