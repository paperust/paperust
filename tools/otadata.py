#!/usr/bin/env python3
"""Builds or decodes the ESP-IDF OTA data partition (0x2000 bytes at 0xE000).

    otadata.py app0|app1 > otadata.bin     image that selects the slot
    otadata.py show otadata.bin            print the slot a dump selects

Each of the two 0x1000 sectors holds one entry: u32 sequence, 20 bytes label, u32 state,
u32 CRC32 of the sequence. The boot slot is (highest valid sequence - 1) mod 2.
"""
import struct
import sys
import zlib

SECTOR = 0x1000
SLOTS = 2


def crc(sequence):
    # esp_rom_crc32_le(UINT32_MAX, &seq, 4): CRC-32 with a zero initial register.
    return zlib.crc32(struct.pack("<I", sequence), 0xFFFFFFFF) & 0xFFFFFFFF


def entry(sequence):
    body = struct.pack("<I20sII", sequence, b"\xff" * 20, 0xFFFFFFFF, crc(sequence))
    return body + b"\xff" * (SECTOR - len(body))


def build(slot):
    # Sequence 1 selects app0, sequence 2 selects app1. The other sector stays erased.
    return entry(slot + 1) + b"\xff" * SECTOR


def decode(data):
    best = None
    for index in range(2):
        sequence, _, _, stored = struct.unpack_from("<I20sII", data, index * SECTOR)
        if sequence != 0xFFFFFFFF and stored == crc(sequence) and (best is None or sequence > best):
            best = sequence
    return None if best is None else (best - 1) % SLOTS


def main(argv):
    if len(argv) == 2 and argv[1] in ("app0", "app1"):
        sys.stdout.buffer.write(build(int(argv[1][3])))
        return 0
    if len(argv) == 3 and argv[1] == "show":
        with open(argv[2], "rb") as source:
            slot = decode(source.read())
        print("no valid entry: boots app0" if slot is None else f"boots app{slot}")
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
