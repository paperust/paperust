#!/usr/bin/env bash
# Builds and runs the C++ oracles from papyrix-reader. Runs in the oracle container: `just oracle <command>`.
#
#   oracle.sh build            build reader-test and papyrix-screens out of tree
#   oracle.sh screens          render all UI scenes to out/oracle/screens/<profile>/*.pgm
#   oracle.sh pages BOOK       dump laid-out pages of a book to out/oracle/pages/<name>/
#   oracle.sh cpp-tests        build and run the C++ unit tests (in the papyrix-reader tree)
#
# The goldens of the libraries are made in their repositories (`just oracle` there):
# paperust-epd (panel traces), paperust-image (conversions and bitmap scenes), paperust-text (text
# helpers), paperust-fonts (built-in fonts), paperust-hyphen (hyphenation), paperust-formats (pages),
# paperust-platform (BQ27220 gauge), paperust-gfx (text scenarios), paperust-ui (UI element scenes)
# and paperust-app (files of the C++ card for the migration).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CPP="${PAPYRIX_CPP:-$ROOT/../papyrix-reader}"
BUILD="$ROOT/target/oracle"
OUT="$ROOT/out/oracle"
JOBS="$(getconf _NPROCESSORS_ONLN)"

[ -f "$CPP/platformio.ini" ] || { echo "papyrix-reader not found at $CPP (set PAPYRIX_CPP)" >&2; exit 1; }

build() {
  cmake -S "$CPP/tools/reader-test" -B "$BUILD/reader-test" -DCMAKE_BUILD_TYPE=Release >/dev/null
  cmake --build "$BUILD/reader-test" --parallel "$JOBS"
  cmake -S "$CPP/tools/screens" -B "$BUILD/screens" -DCMAKE_BUILD_TYPE=Release >/dev/null
  cmake --build "$BUILD/screens" --parallel "$JOBS"
}

case "${1:-}" in
  build)
    build
    ;;
  screens)
    [ -x "$BUILD/screens/papyrix-screens" ] || build
    "$BUILD/screens/papyrix-screens" --self-test
    for profile in x4 x3 touch; do
      rm -rf "$OUT/screens/$profile"
      mkdir -p "$OUT/screens/$profile"
      "$BUILD/screens/papyrix-screens" "$OUT/screens/$profile" "$profile"
      echo "$profile: $(find "$OUT/screens/$profile" -name '*.pgm' | wc -l | tr -d ' ') scenes"
    done
    ;;
  pages)
    book="${2:?usage: oracle.sh pages BOOK}"
    [ -x "$BUILD/reader-test/reader-test" ] || build
    name="$(basename "${book%.*}")"
    rm -rf "$OUT/pages/$name"
    mkdir -p "$OUT/pages/$name"
    "$BUILD/reader-test/reader-test" --dump "$book" "$OUT/pages/$name"
    ;;
  cpp-tests)
    make -C "$CPP" test-build
    make -C "$CPP" test-run
    ;;
  *)
    sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
