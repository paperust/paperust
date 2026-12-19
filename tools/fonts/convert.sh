#!/bin/sh
# Converts the built-in faces to .epdfont version 2 from pinned inputs, with the converter of
# paperust-fonts (tools/epdfont): the faces of version 1 as they were at commit 69298d6, and the
# outlines of Roboto 3.016 (the unhinted TTFs of its release, checked by SHA-256) at the pixel
# sizes the bitmaps were made at. The UI faces (Ubuntu, Noto Sans) keep whole advances.
#
# usage: tools/fonts/convert.sh SIBLINGS OUT_DIR [--kerning]
#   OUT_DIR gets the 15 faces; --kerning adds the kerning classes of Roboto to the reader
#   faces (the test data of crates/paperust-app/testdata/fonts/kerned; the firmware's faces have
#   none until the layout uses it).
set -eu
siblings=$1
out=$2
kerning=--no-kerning
[ "${3:-}" = --kerning ] && kerning=
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$root/out/fonts
mkdir -p "$work/v1" "$out"

url=https://github.com/googlefonts/roboto-3-classic/releases/download/v3.016/Roboto_v3.016.zip
zip=$work/Roboto_v3.016.zip
[ -f "$zip" ] || curl -sSfL -o "$zip" "$url"
echo "1653dbe12f248da8fb0b9920db7b9496cd677ed3981154f6f15285c8bd4e334f  $zip" | shasum -a 256 -c - >/dev/null
unzip -o -q -j "$zip" unhinted/static/Roboto-Regular.ttf unhinted/static/Roboto-Bold.ttf \
  unhinted/static/Roboto-Italic.ttf -d "$work"
shasum -a 256 -c - >/dev/null <<SUMS
39548fd9d6250717a5fcfe00b1b0ade234c1f5be8a40818c37e995c13c844df1  $work/Roboto-Regular.ttf
15216b8c5fd9ccfe4ecfc316eb8038ecb556814cea2f1eabda4c9d41e434becb  $work/Roboto-Bold.ttf
7dd5804207cd9750ae8067caf99805a21700af8dab31cbc1f58f6f30fdfd8193  $work/Roboto-Italic.ttf
SUMS

cargo build -q --release --manifest-path "$siblings/paperust-fonts/Cargo.toml" -p epdfont
epdfont=$siblings/paperust-fonts/target/release/epdfont

ubuntu="Copyright 2010,2011 Canonical Ltd.
This Font Software is licensed under the Ubuntu Font Licence, Version 1.0.
https://ubuntu.com/legal/font-licence"
noto="Copyright The Noto Project Authors (https://github.com/notofonts/latin-greek-cyrillic)
This Font Software is licensed under the SIL Open Font License, Version 1.1.
https://openfontlicense.org"

# face, outline, pixel size (the sizes the converter finds, in steps of 1/64 px)
while read -r face outline size; do
  git -C "$root" show "69298d6:crates/paperust-builtin-fonts/assets/$face.epdfont" > "$work/v1/$face.epdfont"
  # shellcheck disable=SC2086
  "$epdfont" convert "$work/v1/$face.epdfont" "$out/$face.epdfont" \
    --outline "$work/Roboto-$outline.ttf" --size "$size" $kerning 2>/dev/null
done <<FACES
reader_xsmall Regular 25.015625
reader_xsmall_bold Bold 25
reader_xsmall_italic Italic 25
reader_small Regular 29.015625
reader_small_bold Bold 29.015625
reader_small_italic Italic 29.015625
reader_medium Regular 33.03125
reader_medium_bold Bold 33.03125
reader_medium_italic Italic 33.03125
reader_large Regular 38.015625
reader_large_bold Bold 38.03125
reader_large_italic Italic 38.015625
FACES
for face in ui ui_bold small; do
  git -C "$root" show "69298d6:crates/paperust-builtin-fonts/assets/$face.epdfont" > "$work/v1/$face.epdfont"
  case $face in
    small) family="Noto Sans"; style=Regular; license=$noto ;;
    ui) family=Ubuntu; style=Regular; license=$ubuntu ;;
    *) family=Ubuntu; style=Bold; license=$ubuntu ;;
  esac
  "$epdfont" convert "$work/v1/$face.epdfont" "$out/$face.epdfont" --family "$family" --style "$style" \
    --license "$license" 2>/dev/null
done
