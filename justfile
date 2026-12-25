# Paperust: firmware, simulator and tools. Host recipes run inside `nix develop`; firmware builds run in Docker.

# espressif/idf-rust:all_1.95.0.0 (amd64 + arm64), pinned by digest.
fw_image := "espressif/idf-rust@sha256:1e78286d8e88da2624ad003b7c05c8db0a75e6a819b1e45662a1011a0d6d18c0"
# The directory that holds this repository's main checkout and its siblings (the library
# repositories in `libraries` below). Found through the git common directory, so
# a worktree nested anywhere inside the checkout resolves to the same place.
siblings := env("PAPERUST_SIBLINGS", parent_directory(`dirname "$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null || echo "$PWD/.git")"`))
port := env("PAPERUST_PORT", "")
uid := `id -u`
port_arg := if port == "" { "" } else { "--port " + port }
# The library repositories: every one of them is patched in tools/siblings/config.toml.
libraries := "paperust-epd paperust-drivers paperust-image paperust-net paperust-text paperust-fonts paperust-hyphen paperust-doc paperust-layout paperust-formats"

default:
    @just --list

# Format, lint and test the host workspace. The tests and the simulator run with the file
# locking of FatFs in the firmware (tools/fatlock): a file open for writing is not opened again,
# an open file is not opened for writing, deleted or renamed.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p paperust-sim --all-targets --features window -- -D warnings
    tools/fatlock/cargo.sh test --workspace

test:
    tools/fatlock/cargo.sh test --workspace

# Rewrite the snapshots the tests support blessing for from the current code: the page snapshots
# of crates/paperust-app/testdata/pages and the image frames `images_*.pbm` of paperust-image
# (through PAPERUST_IMAGE_DIR).
bless:
    PAPERUST_BLESS=1 tools/fatlock/cargo.sh test --workspace

# Install the shared Cargo configuration of the sibling repositories (tools/siblings/config.toml)
# as .cargo/config.toml of the directory above the checkouts; see docs/PLAN.md 4.8.
siblings:
    #!/usr/bin/env sh
    set -e
    for repo in {{libraries}}; do
      [ -d "{{siblings}}/$repo" ] || echo "warning: {{siblings}}/$repo is missing; Cargo needs every patched repository" >&2
    done
    mkdir -p "{{siblings}}/.cargo"
    target="{{siblings}}/.cargo/config.toml"
    if [ -f "$target" ] && ! cmp -s "$target" tools/siblings/config.toml; then
      echo "$target differs from tools/siblings/config.toml; not overwritten:" >&2
      diff "$target" tools/siblings/config.toml >&2 || true
      exit 1
    fi
    cp tools/siblings/config.toml "$target"
    echo "$target"

fuzz_targets := "bmp epdfont shape http firmware remote_rle remote_script book_txt book_markdown book_fb2 book_html book_epub book_fb2_images book_epub_images book_pages search settings"

# cargo-fuzz wants nightly; RUSTC_BOOTSTRAP lets the stable rustc of the dev shell take its flags.
# Without a sanitizer: the crates have no unsafe code, the fuzzer looks for panics, hangs and
# memory growth (rss_limit_mb; libFuzzer checks single allocations only under a sanitizer).
# Targets: bmp and epdfont (bitmaps and fonts from the card, through the renderer) and shape
# (hostile text through bidi, line breaking and the shaper) in crates/paperust-gfx/fuzz, http
# (the web file manager) in crates/paperust-web/fuzz, firmware (the check of an update image and
# its signature, as an upload or the card brings it) in crates/paperust-platform/fuzz,
# remote_rle and remote_script (a frame uploaded in display mode, the input script of the
# remote API) in crates/paperust-remote/fuzz, and book_txt, book_markdown, book_fb2, book_html
# and book_epub (a book file opened by `book::open_at` and laid out by the paginator to its end,
# then its first notes alone, as their popup does, the first targets of its links, and a search
# for the longest word of its first page, in batches; hyphenated by the pattern files of
# paperust-hyphen where its language has one),
# book_fb2_images and book_epub_images (the same with the pictures converted), book_pages
# (the page cache read from damaged files) and search (a query and a text through the folded
# search of paperust-text, against a plain search of the folded text) in
# crates/paperust-app/fuzz, as is settings (the text of `settings.txt` read, written and read
# again, and the offset of its time zone at a moment). The network parsers of the libraries are fuzzed in paperust-net. A
# fuzz directory with a seeds.py has it write seeds/<target>, read after corpus/<target>.
# Findings land in <crate>/fuzz/artifacts/<target>, logs in <crate>/fuzz/logs.
# Fuzz every target for SECONDS in parallel, or only the named ones (`just fuzz 60 bmp`).
fuzz seconds="300" *targets=fuzz_targets:
    #!/usr/bin/env sh
    set -e
    root="$(pwd)"
    # Seeds first, each directory's once, so no fuzzer reads them while they are written.
    for script in crates/paperust-*/fuzz/seeds.py; do python3 $script; done
    for target in {{targets}}; do
      case $target in
        http) dir=crates/paperust-web/fuzz; seeds="" ;;
        firmware) dir=crates/paperust-platform/fuzz; seeds="seeds/$target" ;;
        remote_*) dir=crates/paperust-remote/fuzz; seeds="seeds/$target" ;;
        # The test books of paperust-formats, the hostile ones among them, its books of tables
        # (fuzz/seeds) and books in languages of the pattern files (seeds/languages) seed the
        # book targets.
        book_*) dir=crates/paperust-app/fuzz; seeds="{{siblings}}/paperust-formats/testdata/books {{siblings}}/paperust-formats/testdata/books/hostile {{siblings}}/paperust-formats/fuzz/seeds seeds/languages" ;;
        # The plain test books seed the search: their first byte is the length of the query.
        search) dir=crates/paperust-app/fuzz; seeds="{{siblings}}/paperust-formats/testdata/books" ;;
        # The samples of the settings of the tests seed their reading.
        settings) dir=crates/paperust-app/fuzz; seeds="$root/crates/paperust-app/testdata/settings" ;;
        # The plain test books, in several scripts, seed the shaper.
        shape) dir=crates/paperust-gfx/fuzz; seeds="{{siblings}}/paperust-formats/testdata/books" ;;
        # The test images of paperust-image, the built-in fonts (version 2, the reader faces
        # kerned) and a face of version 1 seed the renderer targets.
        *) dir=crates/paperust-gfx/fuzz; seeds="{{siblings}}/paperust-image/testdata/images $root/crates/paperust-builtin-fonts/assets $root/crates/paperust-app/testdata/fonts" ;;
      esac
      mkdir -p $dir/logs $dir/corpus/$target
      if [ -f $dir/seeds.py ]; then mkdir -p $dir/seeds/$target; fi
      # New inputs go to corpus/<target>.
      (cd $dir && RUSTC_BOOTSTRAP=1 cargo fuzz run -s none $target corpus/$target $seeds -- \
        -max_total_time={{seconds}} -rss_limit_mb=256 -timeout=10 > logs/$target.log 2>&1) &
    done
    status=0
    for job in $(jobs -p); do wait $job || status=1; done
    for target in {{targets}}; do
      log=$(ls crates/paperust-*/fuzz/logs/$target.log)
      printf '%-16s %s\n' $target "$(grep -E '^Done|^SUMMARY|panicked' $log | head -1)"
    done
    exit $status

# Every fuzz target for SECONDS, as the CI runs them with a short budget (`just fuzz-all 60`).
fuzz-all seconds="120": (fuzz seconds fuzz_targets)

# Run the simulator headless: applies a script of button events and writes frames to out/sim.
sim board="x4pro" *args="":
    tools/fatlock/cargo.sh run -q -p paperust-sim -- --board {{board}} {{args}}

# Run the simulator in a window: arrows = Up/Down, P = Power (hold to sleep or wake), Esc = quit.
sim-window board="x4pro" *args="":
    tools/fatlock/cargo.sh run -q -p paperust-sim --features window -- --board {{board}} --window {{args}}

# Run the remote image in the simulator: the remote API and its page on http://127.0.0.1:PORT/
# (docs/REMOTE.md); the access code is in remote.txt on the card, or give --remote-code.
sim-remote port="8080" board="x4pro" *args="":
    tools/fatlock/cargo.sh run -q -p paperust-sim -- --board {{board}} --remote {{port}} {{args}}

# The example client of the remote API (tools/remote) against the simulator's remote image.
remote-smoke board="x4pro":
    #!/usr/bin/env sh
    set -e
    cargo build -q -p paperust-sim
    sd="$(mktemp -d)"
    log="$sd.log"; : > "$log"
    printf 'Lorem ipsum dolor sit amet.\n\n%.0s' $(seq 200) > "$sd/book.txt"
    tools/fatlock/run.sh "$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/debug/paperust-sim" \
      --board {{board}} --sd "$sd" --remote 0 --remote-code SMOKE123 > "$log" 2>&1 &
    sim=$!
    trap 'kill $sim 2>/dev/null; rm -rf "$sd" "$log"' EXIT
    for _ in $(seq 100); do grep -q '^remote: http' "$log" && break; sleep 0.1; done
    url="$(sed -n 's/^remote: \(http:[^ ]*\) .*/\1/p' "$log" | head -1)"
    python3 tools/remote/example_test.py "$url" SMOKE123 --out out/remote

# The scenario of the device check (tools/cable/check.py, docs/CABLE.md) against the simulator's
# test image; with PORT (`/dev/cu.usbmodem...`) against the device there too, its frames compared
# with the simulator's. ARGS: `--scenario all`, or names of scenarios.
cable-check board="x4pro" port="" *args="":
    #!/usr/bin/env sh
    set -e
    cargo build -q -p paperust-sim
    sim="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/debug/paperust-sim"
    python3 tools/cable/check.py --board {{board}} --sim "$sim" {{ if port == "" { "" } else { "--port " + port } }} --out out/cable {{args}}

# The sibling repositories, read-only at /paperust-*, with the shared `[patch]` at /.cargo/config.toml:
# its paths are relative to /, so the containers resolve the git dependencies as the host does.
sibling_mounts := replace_regex(libraries, '(\S+)', '-v "' + siblings + '/$1":/$1:ro') + ' -v "' + justfile_directory() + '/tools/siblings/config.toml":/.cargo/config.toml:ro'

# The built-in faces converted to .epdfont version 2 from pinned inputs (tools/fonts/convert.sh:
# the faces of version 1 at 69298d6 and the Roboto 3.016 TTFs by SHA-256), the reader faces with
# the kerning of Roboto.
fonts:
    tools/fonts/convert.sh "{{siblings}}" crates/paperust-builtin-fonts/assets

# Checks that the conversion reproduces the built-in faces byte for byte.
fonts-check:
    #!/usr/bin/env sh
    set -e
    tools/fonts/convert.sh "{{siblings}}" out/fonts/check
    for face in crates/paperust-builtin-fonts/assets/*.epdfont; do cmp "$face" "out/fonts/check/$(basename "$face")"; done
    echo "the fonts are reproduced byte for byte"

# Peak heap of the reader under valgrind massif in a Linux container (tools/heap/run.sh):
# the simulator on X3 and X4 and the network sessions; the table goes to out/heap/heap.txt.
heap:
    mkdir -p out/heap
    docker build -q -t paperust-heap tools/heap
    docker run --rm -v "{{justfile_directory()}}":/work:ro {{sibling_mounts}} -v "{{justfile_directory()}}/out/heap":/out -v paperust-heap-target:/target paperust-heap /work/tools/heap/run.sh


fw_mounts := '-v "' + justfile_directory() + '":/work ' + sibling_mounts + ' -v paperust-fw-target:/work/firmware/paperust-fw/target -v paperust-fw-embuild:/work/firmware/paperust-fw/.embuild -v paperust-cargo-registry:/home/esp/.cargo/registry'

# The C3 image: its own target, chip and sdkconfig; the partition table is the same as for C++.
fw_c3_env := "-e MCU=esp32c3 -e 'ESP_IDF_SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.c3.defaults'"
# Extra firmware features, comma-separated, such as `rollback-test` (see firmware/paperust-fw/Cargo.toml).
fw_extra := env("PAPERUST_FW_FEATURES", "")
fw_extra_arg := if fw_extra == "" { "" } else { "," + fw_extra }
# The name of the API the remote crate embeds: a normal image must not contain it.
remote_marker := "paperust-remote-api"
fw_remote_features := ",remote" + fw_extra_arg
# The protocol of the test image, in no other.
cable_marker := "paperust-cable-protocol"
# A release image (PAPERUST_RELEASE set to anything but empty, even `0`) trusts only the
# release keys and is signed with the key at PAPERUST_SIGNING_KEY, which stays outside the
# repository (docs/RELEASE.md). Any other build trusts the development key too and is signed
# with it; a release key signs release images only, and the development key never does.
release := env("PAPERUST_RELEASE", "")
dev_key := "crates/paperust-platform/keys/paperust-development-signing-key.pem"
signing_key := env("PAPERUST_SIGNING_KEY", if release == "" { dev_key } else { "" })
fw_key_arg := if release == "" { ",dev-key" } else { "" }
# The name of the development key: in every image that trusts it, in no release image.
dev_marker := "paperust-development-signing-key"
fw_features := fw_key_arg + fw_extra_arg
fw_remote_all := fw_key_arg + fw_remote_features
fw_cable_all := fw_key_arg + ",cable" + fw_extra_arg

# Build the firmware in Docker and write the application image to out/fw/paperust-<board>.bin.
# One image per chip family, named by its firmware tag: x4pro (ESP32-S3, feature `esp32s3`),
# xteink-c3 (X3 and X4 on ESP32-C3, feature `esp32c3`); the boards are data in paperust-platform.
fw board="x4pro": (_fw board fw_features "")

# The remote image (docs/REMOTE.md), version `<version>+remote`, to out/fw/paperust-<board>-remote.bin;
# on xteink-c3 display mode only.
fw-remote board="x4pro": (_fw board fw_remote_all "-remote")

# The test image driven over the USB cable (docs/CABLE.md), version `<version>+cable`, to
# out/fw/paperust-<board>-cable.bin; `just flash-app1 x4pro-cable` writes it to the spare slot.
fw-cable board="x4pro": (_fw board fw_cable_all "-cable")

_fw board features suffix:
    {{ if board == "x4pro" { "" } else if board == "xteink-c3" { "" } else { error("unknown image " + board + ": x4pro or xteink-c3") } }}
    {{ if signing_key == "" { error("a release image needs PAPERUST_SIGNING_KEY: the path of the release key (docs/RELEASE.md)") } else { "" } }}
    {{ if release == "" { if signing_key != dev_key { error("PAPERUST_SIGNING_KEY signs release images only: set PAPERUST_RELEASE=1, or unset the key for a local build") } else { "" } } else { if signing_key == dev_key { error("a release image is never signed with the development key") } else { "" } } }}
    mkdir -p out/fw
    # Named volumes start root-owned; the image builds as user `esp`.
    docker run --rm -u 0 {{fw_mounts}} {{fw_image}} \
      chown esp:esp /work/firmware/paperust-fw/target /work/firmware/paperust-fw/.embuild /home/esp/.cargo/registry
    docker run --rm {{fw_mounts}} {{ if board == "xteink-c3" { fw_c3_env } else { "" } }} -w /work/firmware/paperust-fw {{fw_image}} \
      {{ if board == "xteink-c3" { "bash -c 'cargo build --release --target riscv32imc-esp-espidf --no-default-features --features esp32c3" + features + " && espflash save-image --chip esp32c3 --flash-size 16mb --partition-table partitions.csv target/riscv32imc-esp-espidf/release/paperust-fw-c3 target/paperust-xteink-c3" + suffix + ".bin'" } else { "bash -c 'bash /work/tools/stackalign/patch-std.sh && cargo build --release --no-default-features --features esp32s3" + features + " && espflash save-image --chip esp32s3 --flash-size 16mb --partition-table partitions.csv target/xtensa-esp32s3-espidf/release/paperust-fw target/paperust-" + board + suffix + ".bin'" } }}
    # The compiler breaks the stack of a caller where a function realigns its own.
    {{ if board == "x4pro" { "docker run --rm " + fw_mounts + " " + fw_image + " bash /work/tools/stackalign/check.sh /work/firmware/paperust-fw/target/xtensa-esp32s3-espidf/release/paperust-fw" } else { "" } }}
    # The build user cannot write to the bind mount on every host; copy the image out as root.
    docker run --rm -u 0 {{fw_mounts}} {{fw_image}} \
      bash -c 'cp /work/firmware/paperust-fw/target/paperust-{{board}}{{suffix}}.bin /work/out/fw/ && chown {{uid}} /work/out/fw/paperust-{{board}}{{suffix}}.bin'
    # The remote code is in the remote image and nowhere else.
    {{ if suffix == "" { "! LC_ALL=C grep -qa " + remote_marker } else { "LC_ALL=C grep -qa " + remote_marker } }} out/fw/paperust-{{board}}{{suffix}}.bin
    # So is the protocol of the test image.
    {{ if suffix == "-cable" { "LC_ALL=C grep -qa " + cable_marker } else { "! LC_ALL=C grep -qa " + cable_marker } }} out/fw/paperust-{{board}}{{suffix}}.bin
    # The development key is trusted by local images and by no release image.
    {{ if release == "" { "LC_ALL=C grep -qa " + dev_marker } else { "! LC_ALL=C grep -qa " + dev_marker } }} out/fw/paperust-{{board}}{{suffix}}.bin
    just sign out/fw/paperust-{{board}}{{suffix}}.bin "{{signing_key}}"
    # Checked as the updater of the board checks it, with the keys of this kind of build.
    cargo run -q -p paperust-platform {{ if release == "" { "--features dev-key " } else { "" } }}--example verify_image -- {{ if board == "x4pro" { "x4pro" } else { "x4" } }} out/fw/paperust-{{board}}{{suffix}}.bin
    ls -l out/fw/paperust-{{board}}{{suffix}}.bin

# The files of a release in out/release: both normal images signed with the release key at
# PAPERUST_SIGNING_KEY, and the signed manifest the update over Wi-Fi reads. VERSION must be the
# one of firmware/paperust-fw/Cargo.toml. Nothing is published (docs/RELEASE.md).
release-files version:
    {{ if release == "" { error("set PAPERUST_RELEASE=1 and PAPERUST_SIGNING_KEY (docs/RELEASE.md)") } else { "" } }}
    just fw x4pro
    just fw xteink-c3
    rm -rf out/release
    mkdir -p out/release
    cp out/fw/paperust-x4pro.bin out/fw/paperust-xteink-c3.bin out/release/
    cargo run -q -p paperust-sign -- manifest "{{version}}" "{{signing_key}}" out/release/paperust-release.txt x4pro=out/release/paperust-x4pro.bin xteink_c3=out/release/paperust-xteink-c3.bin

# Sign a firmware image in place for the updater (paperust_platform::firmware::signature):
# with KEY, else PAPERUST_SIGNING_KEY, else the development key, which only local builds
# trust. The release key stays outside the repository (docs/RELEASE.md).
sign image key=signing_key:
    {{ if key == "" { error("no key: pass KEY or set PAPERUST_SIGNING_KEY") } else { "" } }}
    cargo run -q -p paperust-sign -- sign "{{image}}" "{{key}}"

# Make a new signing key at PATH (mode 0600; never inside the repository) and print the public
# half for RELEASE_KEYS in crates/paperust-platform/src/firmware/signature.rs.
keygen path:
    cargo run -q -p paperust-sign -- keygen "{{path}}"

# Write the Rust image to the spare slot app1 and boot it. The C++ firmware in app0 stays intact.
flash-app1 board="x4pro":
    esptool --chip esp32s3 {{port_arg}} --baud 460800 --after no-reset write-flash -z 0x650000 out/fw/paperust-{{board}}.bin
    tools/otadata.py app1 > out/fw/otadata-app1.bin
    esptool --chip esp32s3 {{port_arg}} write-flash 0xe000 out/fw/otadata-app1.bin

# The whole flash of the device into FILE, before anything is written to it: some 5 minutes. It
# holds the saved Wi-Fi networks of the C++ firmware, so it stays out of the repository.
backup-flash file:
    test ! -e "{{file}}"
    esptool --chip esp32s3 {{port_arg}} --baud 460800 read-flash 0 0x1000000 "{{file}}"

# Boot the C++ firmware in app0 again. Not guaranteed after an update from the settings or
# `/force_update.bin` started from app1: it writes app0, and a failed write that got past the
# first sector leaves app0 erased too.
boot-app0:
    tools/otadata.py app0 > out/fw/otadata-app0.bin
    esptool --chip esp32s3 {{port_arg}} write-flash 0xe000 out/fw/otadata-app0.bin

# Show which slot boots next.
slot:
    esptool {{port_arg}} --after no-reset read-flash 0xe000 0x2000 out/fw/otadata-read.bin
    tools/otadata.py show out/fw/otadata-read.bin

# USB log of the device.
monitor:
    espflash monitor {{port_arg}}
