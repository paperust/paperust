#!/bin/sh
# Builds the FatFs lock emulation (fatlock.c) for this machine into OUT (default
# out/fatlock under the repository) and prints the library's path.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/../../out/fatlock}"
mkdir -p "$out"
case "$(uname)" in
  Darwin) lib="$out/libfatlock.dylib"; flags="-dynamiclib" ;;
  *) lib="$out/libfatlock.so"; flags="-shared -fPIC -ldl" ;;
esac
if [ ! -f "$lib" ] || [ "$here/fatlock.c" -nt "$lib" ]; then
  # Built aside and moved in place: programs started meanwhile load a whole library.
  cc -O2 -Wall -Wextra -Werror $flags -o "$lib.$$" "$here/fatlock.c" -lpthread
  mv -f "$lib.$$" "$lib"
fi
echo "$(cd "$(dirname "$lib")" && pwd)/$(basename "$lib")"
