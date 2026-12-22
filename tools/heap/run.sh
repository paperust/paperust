#!/bin/bash
# Peak heap of the reader under valgrind massif: the simulator on the X3 and X4 profiles (home,
# a novel opened cold and warm as EPUB, as an EPUB of 2000 files, as plain text, as Markdown and
# as FB2, pictures in EPUB and FB2, the reference FB2, the popup of a note in FB2 and EPUB, a link
# followed far into a novel not laid out yet and back in EPUB and FB2, a search of the novel not
# laid out yet in EPUB and FB2 and its match in the last chapter, a search that fills the most
# matches kept and its last match laid out to, the novel in a font family from the card,
# the custom sleep image; the pictures and the sleep image also on the X4 Pro), its web server
# with a novel uploaded and downloaded, alone and with the novel read and its time synced from the
# book's settings (the radio on, the reader kept as that left it: on X3 and X4 the book is
# closed), the Calibre, LocalSend and IPP sessions and the mDNS advertiser of `paperust-net`
# against the fake peers of their tests, and an upload session of `paperust-web`; the novel with
# tables, cold and warm, as EPUB and FB2; the novel in Polish and in Dutch, cold and warm, as
# EPUB and FB2, with the pattern file of paperust-hyphen on the card (pl.hyph is read on the C3,
# nl.hyph is past its limit there) and without it. Runs in the
# image of `tools/heap/Dockerfile` (`just heap`); the repository is at /work, the sibling
# repositories at /paperust-* with their `[patch]` at /.cargo/config.toml, results go to /out.
set -eu
export CARGO_TARGET_DIR=/target
cd /work
cargo build -q --release -p paperust-sim
cargo test -q --release -p paperust-web --no-run 2>/dev/null
# paperust-net is a workspace of its own; its tests build into the same target directory.
(cd /paperust-net && cargo test -q --release --no-run 2>/dev/null)
M="valgrind -q --tool=massif --detailed-freq=1 --threshold=0.0 --peak-inaccuracy=0.0 --time-unit=B --max-snapshots=1000"
SIM=/target/release/paperust-sim
OUT=/out/massif
rm -rf "$OUT"; mkdir -p "$OUT"
python3 /work/tools/heap/genbook.py /tmp/novel.epub
python3 /work/tools/heap/genbook.py /tmp/novel.txt
python3 /work/tools/heap/genbook.py /tmp/novel.md
python3 /work/tools/heap/genbook.py /tmp/novel.fb2
python3 /work/tools/heap/genbook.py /tmp/novel-many.epub
python3 /work/tools/heap/genbook.py /tmp/novel-notes.epub
python3 /work/tools/heap/genbook.py /tmp/novel-links.epub
python3 /work/tools/heap/genbook.py /tmp/novel-links.fb2
python3 /work/tools/heap/genbook.py /tmp/novel-tables.epub
python3 /work/tools/heap/genbook.py /tmp/novel-tables.fb2
python3 /work/tools/heap/genbook.py /tmp/novel-nl.epub
python3 /work/tools/heap/genbook.py /tmp/novel-nl.fb2
python3 /work/tools/heap/genbook.py /tmp/novel-pl.epub
python3 /work/tools/heap/genbook.py /tmp/novel-pl.fb2
# The books with notes of the golden trace.
PAPERUST_SIBLINGS=/ python3 -c "
import sys; sys.path.insert(0, '/work/tools/golden'); import golden
open('/tmp/notes.epub', 'wb').write(golden.notes_epub()); open('/tmp/notes.fb2', 'w').write(golden.notes_fb2())"
# The presses that type "chapter 4" on the keyboard of a search and confirm it, and "magna aliqua"
# (183 matches in the novel, the 100th in chapter 25).
search_keys=$(PAPERUST_SIBLINGS=/ python3 -c "
import sys; sys.path.insert(0, '/work/tools/golden'); import golden; print(golden.search_keys('chapter 4'))")
cap_keys=$(PAPERUST_SIBLINGS=/ python3 -c "
import sys; sys.path.insert(0, '/work/tools/golden'); import golden; print(golden.search_keys('magna aliqua'))")
mkdir -p /tmp/pictures
python3 /work/tools/heap/genimage.py /tmp/pictures
fresh() { rm -rf /tmp/card /tmp/frames; mkdir -p /tmp/card /tmp/frames; [ $# -eq 0 ] || cp "$@" /tmp/card/; }
run_sim() { # name board script
  $M --massif-out-file="$OUT/$1" $SIM --board "$2" --sd /tmp/card --out /tmp/frames --script "$3" >/dev/null 2>&1
}
for board in x3 x4; do
  fresh /tmp/novel.epub
  run_sim "$board-home" $board ""
  run_sim "$board-novel-cold" $board "power,power,idle,down,down,down"
  run_sim "$board-novel-warm" $board "power,power,down,down,down-hold,down"
  fresh /tmp/novel.txt
  run_sim "$board-txt-cold" $board "power,power,idle,down,down,down"
  run_sim "$board-txt-warm" $board "power,power,down,down,down-hold,down"
  fresh /tmp/novel.md
  run_sim "$board-md-cold" $board "power,power,idle,down,down,down"
  run_sim "$board-md-warm" $board "power,power,down,down,down-hold,down"
  fresh /tmp/novel-many.epub
  run_sim "$board-many-cold" $board "power,power,idle,down,down,down"
  run_sim "$board-many-warm" $board "power,power,down,down,down-hold,down"
  fresh /paperust-formats/testdata/books/images.epub
  run_sim "$board-images-epub" $board "power,power,idle,down,down,down,down"
  fresh /tmp/novel.fb2
  run_sim "$board-fb2-cold" $board "power,power,idle,down,down,down"
  run_sim "$board-fb2-warm" $board "power,power,down,down,down-hold,down"
  fresh /paperust-formats/testdata/books/images.fb2
  run_sim "$board-images-fb2" $board "power,power,idle,down,down,down,down"
  fresh /paperust-formats/testdata/books/reference.fb2
  run_sim "$board-fb2" $board "power,power,idle,down,down"
  # Notes (G1): the popup of a long note of an FB2 book (eight pages, through to its last) and of
  # an EPUB book, from the book menu; cold, with the book still being laid out, too.
  fresh /tmp/notes.fb2
  run_sim "$board-notes-fb2" $board "power,power,idle,down,power,up,power,down,down,down,down,down,down,down,back"
  fresh /tmp/notes.epub
  run_sim "$board-notes-epub" $board "power,power,idle,power,up,power,back"
  run_sim "$board-notes-cold" $board "power,power,power,up,power,back"
  # A large EPUB book with notes, cold: a note opened while the layout goes on (on the C3 the
  # layout stops for it and goes on after).
  fresh /tmp/novel-notes.epub
  run_sim "$board-novel-with-notes-cold" $board "power,power,power,up,power,back,idle,down,down,down"
  # Links (G3), cold: from the contents of the novel, "Links on this page" (seven rows below the
  # first in EPUB, whose contents are no chapter; above the chapter row of the contents in FB2),
  # the link to a paragraph deep in the 38th chapter, which lays the book out to it (on the C3 the
  # layout stops while the target is looked for, the whole file of an FB2 book), and "Return"
  # (above the rows of the chapters before) back to the contents.
  fresh /tmp/novel-links.epub
  run_sim "$board-links-epub-cold" $board "power,power,power$(printf ',down%.0s' $(seq 7)),power,power,power$(printf ',up%.0s' $(seq 38)),power,down"
  fresh /tmp/novel-links.fb2
  run_sim "$board-links-fb2-cold" $board "power,power,power,up,power,power,power$(printf ',up%.0s' $(seq 39)),power,down"
  # Search (G4), cold: from the first chapter's row of the book menu, "Search in the book" (the
  # row above), "chapter 4" typed on the keyboard with the buttons, its second match (the
  # heading of chapter 40), which lays the book out to it; on the C3 the layout stops for the
  # search, which reads the whole book from a second source.
  fresh /tmp/novel.epub
  run_sim "$board-search-epub-cold" $board "power,power,power,up,power,$search_keys,down,power,down"
  fresh /tmp/novel.fb2
  run_sim "$board-search-fb2-cold" $board "power,power,power,up,power,$search_keys,down,power,down"
  # The most matches kept (100 on the C3) and the last of them, from the bottom of the list (up
  # from the first match, past "New search" and "Next matches"), laid out to in chapter 25 with
  # the matches kept.
  fresh /tmp/novel.epub
  run_sim "$board-search-cap-epub-cold" $board "power,power,power,up,power,$cap_keys,up,up,up,power,down"
  # Tables (G5): the novel with tables, cold (its first pages, the first table on the third) and
  # laid out to its end, through the table of 1500 rows in chapter 20, then pages turned.
  fresh /tmp/novel-tables.epub
  run_sim "$board-tables-epub-cold" $board "power,power,down,down,down,down"
  run_sim "$board-tables-epub-warm" $board "power,power,idle,down,down,down"
  fresh /tmp/novel-tables.fb2
  run_sim "$board-tables-fb2-cold" $board "power,power,down,down,down,down"
  run_sim "$board-tables-fb2-warm" $board "power,power,idle,down,down,down"
  # Hyphenation patterns from the card (G9): the Polish and the Dutch novel, cold and laid out to
  # its end, with its pattern file (pl.hyph 16 KiB; nl.hyph 64 KiB, past the 32 KiB the C3
  # reads) and without.
  for language in pl nl; do
    for format in epub fb2; do
      for patterns in hyph none; do
        fresh /tmp/novel-$language.$format
        if [ $patterns = hyph ]; then
          mkdir -p /tmp/card/.config/paperust/hyphen
          cp /paperust-hyphen/patterns/$language.hyph /tmp/card/.config/paperust/hyphen/
        fi
        run_sim "$board-$language-$format-$patterns-cold" $board "power,power,down,down,down,down"
        run_sim "$board-$language-$format-$patterns-warm" $board "power,power,idle,down,down,down"
      done
    done
  done
  # A family from the card of .epdfont version 1 (a regular and a bold face), as users have.
  fresh /tmp/novel.epub
  mkdir -p /tmp/card/.config/paperust/fonts/Card
  cp /work/crates/paperust-app/testdata/fonts/reader_small_v1.epdfont /tmp/card/.config/paperust/fonts/Card/regular.epdfont
  cp /work/crates/paperust-app/testdata/fonts/reader_small_v1.epdfont /tmp/card/.config/paperust/fonts/Card/bold.epdfont
  printf 'reader_font_small=Card\n' > /tmp/card/.config/paperust/settings.txt
  run_sim "$board-card-font" $board "power,power,idle,down,down,down"
  # The custom sleep image converted at the first sleep, from pictures of the largest size.
  for picture in baseline.jpg progressive.jpg rgba.png; do
    fresh
    mkdir -p /tmp/card/.config/paperust/sleep
    printf 'sleep_screen=Custom image\n' > /tmp/card/.config/paperust/settings.txt
    cp "/tmp/pictures/$picture" /tmp/card/.config/paperust/sleep/image
    run_sim "$board-sleep-${picture%.*}" $board "power-hold"
  done
done
# The X4 Pro (the Full profile, with its larger picture budget): the books with pictures and the
# custom sleep image.
fresh /paperust-formats/testdata/books/images.epub
run_sim "x4pro-images-epub" x4pro "power,power,idle,down,down,down,down"
fresh /paperust-formats/testdata/books/images.fb2
run_sim "x4pro-images-fb2" x4pro "power,power,idle,down,down,down,down"
for picture in baseline.jpg progressive.jpg rgba.png; do
  fresh
  mkdir -p /tmp/card/.config/paperust/sleep
  printf 'sleep_screen=Custom image\n' > /tmp/card/.config/paperust/settings.txt
  cp "/tmp/pictures/$picture" /tmp/card/.config/paperust/sleep/image
  run_sim "x4pro-sleep-${picture%.*}" x4pro "power-hold"
done
for test in "calibre_net a_book_is_received_and_another_deleted" \
            "localsend_net the_device_announces_itself_and_answers_senders" \
            "ipp_net jobs_are_printed_to_printouts" \
            "mdns the_advertiser_answers_on_a_socket_and_says_goodbye" \
            "server uploads_replace_files_safely"; do
  set -- $test
  # The newest build: the target volume persists and may hold binaries of older layouts.
  binary=$(find /target/release -type f -perm -u+x -name "$1-*" -printf '%T@ %p\n' | grep -v '\.d$' | sort -rn | head -1 | cut -d' ' -f2)
  $M --massif-out-file="$OUT/test-$1" "$binary" --exact "$2" --test-threads 1 >/dev/null 2>&1
done
serve_sim() { # name board script: after the script the simulator serves the card, which gets the
  # novel uploaded, listed and downloaded
  $M --massif-out-file="$OUT/$1" $SIM --board "$2" --sd /tmp/card --out /tmp/frames --script "$3" --web 8080 --web-code HEAPTEST >/dev/null 2>&1 &
  server=$!
  for _ in $(seq 60); do curl -s -o /dev/null -H "X-Paperust-Code: HEAPTEST" http://127.0.0.1:8080/api/status && break; sleep 1; done
  curl -s -H "Expect:" -H "X-Paperust-Code: HEAPTEST" -o /dev/null -F "file=@/tmp/novel.epub;filename=upload.epub" "http://127.0.0.1:8080/upload?path=%2F"
  curl -s -o /dev/null -H "X-Paperust-Code: HEAPTEST" "http://127.0.0.1:8080/api/files?path=%2F"
  curl -s -o /dev/null -H "X-Paperust-Code: HEAPTEST" "http://127.0.0.1:8080/download?path=%2Fnovel.epub"
  sleep 2
  kill -TERM $server; wait $server || true
}
fresh /tmp/novel.epub
serve_sim web x3 ""
# Three pages of the novel turned, the book menu (on the first chapter), its settings (five rows
# above), "All settings" (the last row of the reading group, two up from its first setting), the
# clock group, "Sync time", "Join Network", the open network: the radio is on. The novel is laid
# out to its end first, or (cold) only its first pages are, the rest left for idle time.
sync_time="down,down,down,power,up,up,up,up,up,power,up,up,power,down,down,power,down,power,power,down,power"
for board in x3 x4; do
  fresh /tmp/novel.epub
  serve_sim "$board-book-radio" $board "power,power,idle,$sync_time"
  fresh /tmp/novel.epub
  serve_sim "$board-book-cold-radio" $board "power,power,$sync_time"
done
python3 /work/tools/heap/analyze.py --top=5 "$OUT"/* | tee /out/heap.txt
