# PapyriX Rust port. Host recipes run inside `nix develop`; firmware builds run in Docker.

# espressif/idf-rust:all_1.95.0.0 (amd64 + arm64), pinned by digest.
fw_image := "espressif/idf-rust@sha256:1e78286d8e88da2624ad003b7c05c8db0a75e6a819b1e45662a1011a0d6d18c0"
cpp_dir := env("PAPYRIX_CPP", justfile_directory() / ".." / "papyrix-reader")
port := env("PAPYRIX_PORT", "")
port_arg := if port == "" { "" } else { "--port " + port }

default:
    @just --list

# Format, lint and test the host workspace.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

test:
    cargo test --workspace

# Run the simulator (headless in phase 0).
sim board="x4pro" *args="":
    cargo run -p papyrix-sim -- --board {{board}} {{args}}

# C++ oracles in a Linux container: build | screens | pages BOOK | cpp-tests (see tools/oracle/oracle.sh).
oracle *args="build":
    docker build -q -t papyrix-rs-oracle -f docker/oracle.Dockerfile docker
    docker run --rm \
      -v "{{justfile_directory()}}":/work/papyrix-rs \
      -v "{{cpp_dir}}":/work/papyrix-reader \
      -e PAPYRIX_CPP=/work/papyrix-reader \
      papyrix-rs-oracle tools/oracle/oracle.sh {{args}}

fw_mounts := '-v "' + justfile_directory() + '":/work -v papyrix-rs-fw-target:/work/firmware/papyrix-fw/target -v papyrix-rs-fw-embuild:/work/firmware/papyrix-fw/.embuild -v papyrix-rs-cargo-registry:/home/esp/.cargo/registry'

# Build the firmware in Docker and write the application image to out/fw/papyrix-<board>.bin.
fw board="x4pro":
    mkdir -p out/fw
    # Named volumes start root-owned; the image builds as user `esp`.
    docker run --rm -u 0 {{fw_mounts}} {{fw_image}} \
      chown esp:esp /work/firmware/papyrix-fw/target /work/firmware/papyrix-fw/.embuild /home/esp/.cargo/registry
    docker run --rm {{fw_mounts}} -w /work/firmware/papyrix-fw {{fw_image}} \
      bash -c 'cargo build --release --no-default-features --features {{board}} && espflash save-image --chip esp32s3 target/xtensa-esp32s3-espidf/release/papyrix-fw /work/out/fw/papyrix-{{board}}.bin'
    ls -l out/fw/papyrix-{{board}}.bin

# Write the Rust image to the spare slot app1 and boot it. The C++ firmware in app0 stays intact.
flash-app1 board="x4pro":
    esptool --chip esp32s3 {{port_arg}} --baud 460800 --after no-reset write-flash -z 0x650000 out/fw/papyrix-{{board}}.bin
    tools/otadata.py app1 > out/fw/otadata-app1.bin
    esptool --chip esp32s3 {{port_arg}} write-flash 0xe000 out/fw/otadata-app1.bin

# Boot the C++ firmware in app0 again.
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
