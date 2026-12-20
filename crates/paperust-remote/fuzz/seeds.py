#!/usr/bin/env python3
"""Writes the seed inputs of the remote fuzz targets to seeds/<target>/, from the cases of
src/rle.rs and src/script.rs. `just fuzz` runs it; each seed starts with the byte the target
takes first (a read size or a step limit)."""

import os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "seeds")


def write(target, name, data):
    folder = os.path.join(ROOT, target)
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, name), "wb") as out:
        out.write(data)


# A white row with a black run, literals, a skipped 128 and a cut literal.
write("remote_rle", "frame", b"\x05" + b"\x81\xff\xfd\x00\x02\x01\x02\x03\x80\x7f\xaa")
write("remote_rle", "bytes", b"\x40" + bytes(range(40)) + b"\xff" * 300)
write("remote_script", "walk", b"\x40up,down-hold,power-repeat:3,tap:240:400,swipe-left,idle,wait:2,restart,unplug")
write("remote_script", "bounded", b"\x03confirm,back-repeat:1000,left,right")
