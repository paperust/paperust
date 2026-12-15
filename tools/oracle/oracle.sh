#!/usr/bin/env bash
# Builds and runs the C++ oracles from papyrix-reader. Runs in the oracle container: `just oracle <command>`.
#
#   oracle.sh build            build reader-test and papyrix-screens out of tree
#   oracle.sh screens          render all UI scenes to out/oracle/screens/<profile>/*.pgm
#   oracle.sh pages BOOK       dump laid-out pages of a book to out/oracle/pages/<name>/
#   oracle.sh gfx              render the text scenarios testdata/golden/gfx and the UI element
#                              scenes testdata/golden/ui
#   oracle.sh migrate          files of the C++ /.papyrix folder -> testdata/golden/migrate (paperust-migrate)
#   oracle.sh cpp-tests        build and run the C++ unit tests (in the papyrix-reader tree)
#   oracle.sh bq27220          writes of the C++ BQ27220 design-capacity load on its test's gauge
#                              model -> out/oracle/bq27220.txt (xteink_c3_power tests)
#
# The goldens of the libraries are made in their repositories (`just oracle` there):
# paperust-epd (panel traces), paperust-image (conversions and bitmap scenes), paperust-book
# (pages, fonts, hyphenation, text helpers).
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
  migrate)
    cmake -S "$ROOT/tools/oracle/migrate" -B "$BUILD/migrate" -DROOT="$CPP" -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build "$BUILD/migrate" --parallel "$JOBS" | tail -2
    rm -rf "$ROOT/testdata/golden/migrate"
    "$BUILD/migrate/migrate_oracle" "$ROOT/testdata/golden/migrate"
    ;;
  gfx)
    cmake -S "$ROOT/tools/oracle/gfx" -B "$BUILD/gfx" -DROOT="$CPP" -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build "$BUILD/gfx" --parallel "$JOBS" | tail -2
    rm -rf "$ROOT/testdata/golden/gfx"
    mkdir -p "$ROOT/testdata/golden/gfx"
    "$BUILD/gfx/gfx_oracle" text "$ROOT/testdata/golden/gfx"
    rm -rf "$ROOT/testdata/golden/ui"
    mkdir -p "$ROOT/testdata/golden/ui"
    "$BUILD/gfx/ui_oracle" "$ROOT/testdata/golden/ui"
    ;;
  bq27220)
    cmake -S "$ROOT/tools/oracle/bq27220" -B "$BUILD/bq27220" -DROOT="$CPP" -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build "$BUILD/bq27220" --parallel "$JOBS" | tail -2
    mkdir -p "$OUT"
    "$BUILD/bq27220/bq27220_oracle" | tee "$OUT/bq27220.txt"
    ;;
  cpp-tests)
    make -C "$CPP" test-build
    make -C "$CPP" test-run
    ;;
  *)
    sed -n '2,15p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
