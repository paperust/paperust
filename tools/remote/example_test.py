#!/usr/bin/env python3
"""An example test over the remote API: drives the reader, then shows a picture in display mode.

    python3 tools/remote/example_test.py http://10.0.0.7:8080 K7Q2M9XD [--out DIR]

`just remote-smoke` runs it against the simulator (`paperust-sim --remote`). It needs Pillow.
"""

import argparse
import os
import sys
import time

from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from paperust_remote import ApiError, Device  # noqa: E402


def wait_for_mode(device, mode, seconds=20):
    """Waits until the device answers again in `mode`, after a restart."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            status = device.status()
            if status["mode"] == mode:
                return status
        except (ApiError, OSError):
            pass
        time.sleep(0.3)
    raise AssertionError(f"the device did not come back in {mode} mode")


def reader(device, out):
    status = device.status()
    if status["mode"] != "remote":
        device.set_mode("remote")
        status = wait_for_mode(device, "remote")
    print(
        f"{status['board']} {status['version']}, {status['link']['ip']}, frame {status['frame']['seq']}"
    )
    start = status["frame"]["seq"]
    device.frame_image().save(os.path.join(out, "start.png"))

    # The library: a new frame, shown once the reader rests.
    idle = device.press("down")
    assert idle and idle["seq"] > start, idle
    shown = device.frame()
    assert shown.seq == idle["seq"] and shown.width == status["frame"]["panel"][0]
    device.frame_image().save(os.path.join(out, "library.png"))

    # A long poll: no frame comes without input.
    assert device.frame(after=shown.seq, wait_ms=500) is None

    try:
        device.input("wait:3")
        raise AssertionError("a step that is not input was taken")
    except ApiError as error:
        assert error.status == 400, error

    device.restart()
    wait_for_mode(device, "remote")
    print("reader: ok")


def display(device, out):
    device.set_mode("display")
    status = wait_for_mode(device, "display")
    panel_width, panel_height = status["frame"]["panel"]

    # A black square in the top left corner of the screen held in portrait.
    picture = Image.new("L", (panel_height, panel_width), 255)
    ImageDraw.Draw(picture).rectangle((0, 0, 99, 99), fill=0)
    # The C3 keeps the frames shown only once a client watches.
    device.watch()
    shown = device.show_image(picture)
    print(f"display: frame {shown['seq']} shown")
    screen = device.frame_image().convert("L")
    screen.save(os.path.join(out, "display.png"))
    assert screen.size == (panel_height, panel_width), screen.size
    assert (
        screen.getpixel((10, 10)) == 0
        and screen.getpixel((panel_height - 10, panel_width - 10)) == 255
    )

    following, _ = device.events()
    print(f"display: {following} buttons pressed on the device so far")

    device.set_mode("remote")
    wait_for_mode(device, "remote")
    print("display: ok")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("url")
    parser.add_argument("code")
    parser.add_argument(
        "--out", default="out/remote", help="where the frames go as PNG"
    )
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    device = Device(args.url, args.code)
    reader(device, args.out)
    display(device, args.out)
    print(f"all passed; frames in {args.out}")


if __name__ == "__main__":
    main()
