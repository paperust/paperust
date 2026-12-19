#!/bin/sh
# Runs a program (a test binary, the simulator) with the FatFs lock rules of the firmware
# (fatlock.c): the Cargo runner of `just test` and `just check`.
set -e
lib="$("$(dirname "$0")/build.sh")"
case "$(uname)" in
  Darwin) export DYLD_INSERT_LIBRARIES="$lib" ;;
  *) export LD_PRELOAD="$lib${LD_PRELOAD:+:$LD_PRELOAD}" ;;
esac
exec "$@"
