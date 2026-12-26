#!/usr/bin/env bash
# Fails when a function of an Xtensa ELF realigns its stack without `movsp`.
#
# The compiler moves the stack pointer of a function with a local aligned to more than 32 bytes
# by a plain `add` after `entry` (https://github.com/espressif/llvm-project/issues/140). An
# interrupt between the two saves the registers of the caller below the old pointer, and they
# are read back from below the new one: the caller goes on with a wrong stack. On the X4 Pro
# `std::sync::mpsc::channel`, whose blocks are aligned to 64 bytes, crashed up to one start in ten;
# patch-std.sh lowers that alignment. Keep locals of our own at 16 bytes or
# less: 32 is not honoured, and this check does not see it.
#
# Usage: check.sh ELF, with the toolchain of the firmware image installed.
set -euo pipefail

objdump="$(find "$HOME/.rustup/toolchains/esp/xtensa-esp-elf" -name xtensa-esp-elf-objdump -type f | head -1)"
[ -n "$objdump" ] || { echo "stackalign: no xtensa-esp-elf-objdump" >&2; exit 1; }

"$objdump" -d -C --no-show-raw-insn "$1" | awk '
    # In every realigned frame: the offset to the next boundary, then the move by it.
    /^[0-9a-f]+ <.*>:$/ { name = $0; offset = ""; next }
    $2 == "entry" { entries++ }
    $2 ~ /^add(\.n)?$/ && $3 == "a1," && $4 == "a1," && $5 == offset { print "stackalign: " name; found++ }
    { offset = ""; if ($2 == "sub" && $5 == substr($3, 1, length($3) - 1)) offset = $5 }
    END {
        if (entries < 1000) { print "stackalign: only " entries + 0 " functions read"; exit 1 }
        if (found) { print "stackalign: " found " functions move the stack pointer with an add, see tools/stackalign/check.sh"; exit 1 }
        print "stackalign: " entries " functions, none realigns its stack"
    }'
