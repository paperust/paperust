#!/usr/bin/env python3
"""Writes the seed inputs of the firmware fuzz target to seeds/firmware/. The target takes a read
size and two bytes of flags, then the image or the parts it lays an image out of (see
fuzz_targets/firmware.rs): the seeds ask for the image kinds of the tests in src/firmware/tests.rs,
a signed Paperust image, an unsigned PapyriX one with the board tag, and a bare header."""

import os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "seeds", "firmware")
LAY_OUT, CHIP_FROM_INPUT, SHA, DESCRIPTOR, NAMED, TAGGED, UNSIGNED_FOREIGN, SIGN = (
    1, 2, 4, 8, 16, 32, 64, 128)


def write(name, piece, flags, raw):
    os.makedirs(ROOT, exist_ok=True)
    with open(os.path.join(ROOT, name), "wb") as out:
        out.write(bytes([piece]) + flags.to_bytes(2, "little") + raw)


# The header: magic, two segments, flash settings, an entry point; then a segment header with a
# load address and 16 bytes of data.
header = bytes([0xE9, 0x01, 0x02, 0x20]) + bytes(8) + bytes([0x09, 0x00]) + bytes(10)
segment = bytes([0x00, 0x00, 0xC0, 0x3F, 0x10, 0x00, 0x00, 0x00]) + bytes(range(16))
write("signed", 0x10, LAY_OUT | SHA | DESCRIPTOR | NAMED | TAGGED | SIGN, header + segment)
write("signed-by-pieces", 0x01, LAY_OUT | DESCRIPTOR | NAMED | SIGN, header + segment)
write("papyrix", 0x40, LAY_OUT | SHA | TAGGED | UNSIGNED_FOREIGN, header + segment)
write("foreign-chip", 0x40, LAY_OUT | CHIP_FROM_INPUT | DESCRIPTOR, header[:12] + b"\x05\x00" + header[14:])
write("raw", 0x40, 0, header + segment)
