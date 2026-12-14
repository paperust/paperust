# PapyriX Rust port. Host recipes run inside `nix develop`; firmware builds run in Docker.

# espressif/idf-rust:all_1.95.0.0 (amd64 + arm64), pinned by digest.
fw_image := "espressif/idf-rust@sha256:1e78286d8e88da2624ad003b7c05c8db0a75e6a819b1e45662a1011a0d6d18c0"
cpp_dir := env("PAPYRIX_CPP", justfile_directory() / ".." / "papyrix-reader")
port := env("PAPERUST_PORT", "")
uid := `id -u`
port_arg := if port == "" { "" } else { "--port " + port }

default:
    @just --list

# Format, lint and test the host workspace.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p paperust-sim --all-targets --features window -- -D warnings
    cargo test --workspace

test:
    cargo test --workspace

fuzz_targets := "zip fb2 markdown txt html_normalizer html_chapter opf toc css epub bmp jpeg png epdfont http"

# cargo-fuzz wants nightly; RUSTC_BOOTSTRAP lets the stable rustc of the dev shell take its flags.
# Without a sanitizer: the crates have no unsafe code, the fuzzer looks for panics, hangs and
# memory growth (rss_limit_mb; libFuzzer checks single allocations only under a sanitizer).
# Findings land in fuzz/artifacts/<target>, logs in fuzz/logs.
# Fuzz the parsers: every target for SECONDS in parallel, or only the named ones (`just fuzz 60 css`).
fuzz seconds="300" *targets=fuzz_targets:
    #!/usr/bin/env sh
    set -e
    cd fuzz
    mkdir -p logs
    for target in {{targets}}; do
      mkdir -p corpus/$target
      # The test books (with hostile/, read recursively), images and fonts seed every target; new inputs go to corpus/<target>.
      RUSTC_BOOTSTRAP=1 cargo fuzz run -s none $target corpus/$target ../testdata/books ../testdata/images ../assets/fonts -- \
        -max_total_time={{seconds}} -rss_limit_mb=256 -timeout=10 > logs/$target.log 2>&1 &
    done
    status=0
    for job in $(jobs -p); do wait $job || status=1; done
    for target in {{targets}}; do printf '%-16s %s\n' $target "$(grep -E '^Done|^SUMMARY|panicked' logs/$target.log | head -1)"; done
    exit $status

# Run the simulator headless: applies a script of button events and writes frames to out/sim.
sim board="x4pro" *args="":
    cargo run -q -p paperust-sim -- --board {{board}} {{args}}

# Run the simulator in a window: arrows = Up/Down, P = Power (hold to sleep or wake), Esc = quit.
sim-window board="x4pro" *args="":
    cargo run -q -p paperust-sim --features window -- --board {{board}} --window {{args}}

# Peak heap of the reader under valgrind massif in a Linux container (tools/heap/run.sh):
# the simulator on X3 and X4 and the network sessions; the table goes to out/heap/heap.txt.
heap:
    mkdir -p out/heap
    docker build -q -t paperust-heap tools/heap
    docker run --rm -v "{{justfile_directory()}}":/work:ro -v "{{justfile_directory()}}/out/heap":/out -v paperust-heap-target:/target paperust-heap /work/tools/heap/run.sh

# C++ oracles in a Linux container: build | screens | pages BOOK | cpp-tests (see tools/oracle/oracle.sh).
oracle *args="build":
    docker build -q -t paperust-oracle -f docker/oracle.Dockerfile docker
    docker run --rm \
      -v "{{justfile_directory()}}":/work/paperust \
      -v "{{cpp_dir}}":/work/papyrix-reader \
      -e PAPYRIX_CPP=/work/papyrix-reader \
      paperust-oracle tools/oracle/oracle.sh {{args}}

fw_mounts := '-v "' + justfile_directory() + '":/work -v paperust-fw-target:/work/firmware/paperust-fw/target -v paperust-fw-embuild:/work/firmware/paperust-fw/.embuild -v paperust-cargo-registry:/home/esp/.cargo/registry'

# The C3 image: its own target, chip and sdkconfig; the partition table is the same as for C++.
fw_c3_env := "-e MCU=esp32c3 -e 'ESP_IDF_SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.c3.defaults'"
fw_c3_build := "bash -c 'cargo build --release --target riscv32imc-esp-espidf --no-default-features --features xteink-c3 && espflash save-image --chip esp32c3 --flash-size 16mb --partition-table partitions.csv target/riscv32imc-esp-espidf/release/paperust-fw-c3 target/paperust-xteink-c3.bin'"

# Build the firmware in Docker and write the application image to out/fw/paperust-<board>.bin.
# Boards: x4pro (ESP32-S3), xteink-c3 (X3 and X4 on ESP32-C3, one image for both).
fw board="x4pro":
    mkdir -p out/fw
    # Named volumes start root-owned; the image builds as user `esp`.
    docker run --rm -u 0 {{fw_mounts}} {{fw_image}} \
      chown esp:esp /work/firmware/paperust-fw/target /work/firmware/paperust-fw/.embuild /home/esp/.cargo/registry
    docker run --rm {{fw_mounts}} {{ if board == "xteink-c3" { fw_c3_env } else { "" } }} -w /work/firmware/paperust-fw {{fw_image}} \
      {{ if board == "xteink-c3" { fw_c3_build } else { "bash -c 'cargo build --release --no-default-features --features " + board + " && espflash save-image --chip esp32s3 --flash-size 16mb --partition-table partitions.csv target/xtensa-esp32s3-espidf/release/paperust-fw target/paperust-" + board + ".bin'" } }}
    # The build user cannot write to the bind mount on every host; copy the image out as root.
    docker run --rm -u 0 {{fw_mounts}} {{fw_image}} \
      bash -c 'cp /work/firmware/paperust-fw/target/paperust-{{board}}.bin /work/out/fw/ && chown {{uid}} /work/out/fw/paperust-{{board}}.bin'
    ls -l out/fw/paperust-{{board}}.bin

# Write the Rust image to the spare slot app1 and boot it. The C++ firmware in app0 stays intact.
flash-app1 board="x4pro":
    esptool --chip esp32s3 {{port_arg}} --baud 460800 --after no-reset write-flash -z 0x650000 out/fw/paperust-{{board}}.bin
    tools/otadata.py app1 > out/fw/otadata-app1.bin
    esptool --chip esp32s3 {{port_arg}} write-flash 0xe000 out/fw/otadata-app1.bin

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
