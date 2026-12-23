#!/usr/bin/env python3
"""The device check over the USB cable (docs/CABLE.md): runs one scenario on the simulator's test
image and, with `--port`, on a device with the test image at the same time; compares their frames
and looks through the log of the device.

    python3 tools/cable/check.py --board x4pro --sim target/debug/paperust-sim [--port /dev/cu.usbmodem1101]

`just cable-check` builds the simulator and runs it. The frames go to OUT/<sim or device>/, the log
of the device to OUT/device.log. It fails when a step fails, a frame differs or the log shows a
panic.
"""

import argparse
import io
import os
import shutil
import sys
import tempfile
import threading
import time
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from paperust_cable import Cable, Port, Simulator  # noqa: E402

# 2026-12-20 12:00:00 UTC.
UTC = 1797768000
SETTINGS = b"language=English\n"
PICTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "pictures")
# The least of the main task's stack that must never have been used.
STACK_LEFT = 2048


def text_book(paragraph, count):
    return "\n\n".join(f"{index}. {paragraph}" for index in range(1, count + 1)).encode()


def epub():
    """A book of three chapters with styles, pictures of every decoder, a list and a table."""
    pictures = sorted(os.listdir(PICTURES))
    shown = "".join(f'<p><img src="{name}" alt=""/></p>' for name in pictures)
    chapters = [
        f"""<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter {n}</title></head><body>
<h1>Chapter {n}</h1><p><b>Bold</b>, <i>italic</i> and plain words of chapter {n}.</p>{shown if n == 1 else ""}
<ul><li>one</li><li>two</li></ul><table><tr><td>a</td><td>b</td></tr></table>
{"".join(f"<p>Paragraph {p} of chapter {n}: the quick brown fox jumps over the lazy dog, again and again.</p>" for p in range(40))}
</body></html>"""
        for n in (1, 2, 3)
    ]
    items = "".join(f'<item id="c{n}" href="c{n}.xhtml" media-type="application/xhtml+xml"/>' for n in (1, 2, 3))
    kinds = {".jpg": "image/jpeg", ".png": "image/png"}
    items += "".join(
        f'<item id="{name}" href="{name}" media-type="{kinds[os.path.splitext(name)[1]]}"/>' for name in pictures
    )
    spine = "".join(f'<itemref idref="c{n}"/>' for n in (1, 2, 3))
    package = f"""<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">cable-check</dc:identifier>
<dc:title>A Test Book</dc:title><dc:creator>Paperust</dc:creator><dc:language>en</dc:language><meta name="cover" content="progressive.jpg"/></metadata>
<manifest>{items}</manifest><spine>{spine}</spine></package>"""
    container = """<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as book:
        # Fixed dates: the same bytes in every run.
        def add(name, text, how=zipfile.ZIP_DEFLATED):
            info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            info.compress_type = how
            book.writestr(info, text)

        add("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        add("META-INF/container.xml", container)
        add("book.opf", package)
        for n, chapter in enumerate(chapters, 1):
            add(f"c{n}.xhtml", chapter)
        for name in pictures:
            with open(os.path.join(PICTURES, name), "rb") as picture:
                add(name, picture.read(), zipfile.ZIP_STORED if name.endswith(".jpg") else zipfile.ZIP_DEFLATED)
    return out.getvalue()


BOOKS = {
    "/A Test Book.epub": epub(),
    "/plain.txt": text_book("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod.", 200),
    "/русский.txt": text_book("Съешь же ещё этих мягких французских булок, да выпей чаю.", 200),
}


class Run:
    """The scenario on one device."""

    def __init__(self, name, port, out, log=None):
        self.name = name
        self.out = os.path.join(out, name)
        shutil.rmtree(self.out, ignore_errors=True)
        os.makedirs(self.out)
        self.device = Cable(port, log)
        self.frames = []
        self.steps = []
        self.stack = []
        self.error = None
        self.finished = False

    def shot(self, name):
        """Keeps the frame shown now under `name`."""
        frame = self.device.frame()
        self.frames.append((name, frame))
        frame.save(os.path.join(self.out, f"{len(self.frames):02}-{name}.png"))

    def press(self, name, expected, script):
        """Presses, waits until the reader rests on the screen `expected`, keeps the frame."""
        self.device.watch()
        began = time.monotonic()
        _, screen = self.device.press(script, 60)
        self.steps.append((name, screen, time.monotonic() - began))
        self.shot(name)
        self.stack.append(self.device.status()["heap"]["stack_unused"])
        assert screen == expected, f"{name}: the screen {screen}, not {expected}"

    def ready(self):
        """After a start: the battery and the time of the check, and the first screen."""
        self.device.hello()
        self.device.pretend(80, UTC)
        self.device.watch()
        self.device.wait_idle(60)

    def run(self):
        try:
            self.scenario()
            self.finished = True
        except Exception as error:  # noqa: BLE001 - whatever stops a run fails the check
            self.error = f"{type(error).__name__}: {error}"
        finally:
            self.device.close()

    def scenario(self):
        device = self.device
        device.hello()
        # The folder of the test image alone: the card of the owner is out of its reach.
        device.clear()
        assert "book" not in " ".join(device.list()).lower(), "the card is not empty"
        for path, data in BOOKS.items():
            device.put(path, data)
            assert device.get(path) == data, f"{path} came back changed"
        device.put("/.config/paperust/settings.txt", SETTINGS)
        device.restart()
        self.ready()
        status = device.status()
        print(f"{self.name}: {status['board']} {status['image']} {status['version']}, heap {status['heap']}")

        # Up, Down and Power do it all on every board.
        self.press("settings", "settings", "up")
        self.press("group", "settings", "power")
        self.press("list", "settings", "down, power")
        self.press("home", "home", "back, back, back")
        self.press("library", "library", "down")
        self.press("epub", "reader", "power")
        for page in range(1, 6):
            self.press(f"epub-page-{page}", "reader", "down")
        self.press("epub-back", "reader", "up")
        self.press("menu", "book menu", "power")
        # From the first of the three chapters round to "Continue reading", then "Library".
        self.press("library-again", "library", "down, down, down, down, power")
        self.press("text", "reader", "down, power")
        self.press("text-page", "reader", "down")
        self.press("text-menu", "book menu", "power")
        self.press("library-third", "library", "down, power")
        self.press("cyrillic", "reader", "down, power")

        # A restart goes back to where the reader was; a sleep is one too.
        device.restart()
        self.ready()
        self.press("after-restart", "reader", "down")
        device.sleep(3)
        self.ready()
        self.press("after-sleep", "reader", "down")
        # A folder is told from a file.
        device.put("/Shelf/inside.txt", text_book("A book in a folder.", 20))
        self.press("last-menu", "book menu", "power")
        self.press("library-folder", "library", "down, power")
        self.press("folder", "library", "down, power")
        self.press("folder-text", "reader", "down, power")
        heap = device.status()["heap"]
        print(f"{self.name}: heap {heap}")
        # The mark starts anew with every start, so each step has its own; the simulator has none.
        unused = min(self.stack)
        assert unused == 0 or unused >= STACK_LEFT, f"only {unused} B of the stack were never used"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--board", default="x4pro")
    parser.add_argument("--sim", required=True, help="the simulator's binary")
    parser.add_argument("--port", help="the USB port of a device with the test image")
    parser.add_argument("--out", default="out/cable")
    options = parser.parse_args()
    if options.port == "":
        parser.error("--port is empty")
    os.makedirs(options.out, exist_ok=True)

    failed = False
    with tempfile.TemporaryDirectory() as card, open(os.path.join(options.out, "device.log"), "w") as log:
        runs = [Run("sim", Simulator(options.sim, options.board, card), options.out)]
        if options.port:
            runs.append(Run("device", Port(options.port), options.out, log))
        threads = [threading.Thread(target=run.run) for run in runs]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
    for run in runs:
        print(f"{run.name}: {len(run.frames)} frames in {run.out}")
        if not run.finished:
            print(f"{run.name}: FAILED: {run.error}")
            failed = True
        for line in run.device.failures:
            print(f"{run.name}: the log: {line}")
            failed = True
    if options.port:
        sim, device = runs
        failed |= [name for name, _ in sim.frames] != [name for name, _ in device.frames]
        rows = zip(sim.frames, device.frames, device.steps, device.stack)
        for (name, expected), (_, shown), (_, screen, seconds), unused in rows:
            pixels = shown.differs(expected)
            same = pixels == 0
            failed |= not same
            verdict = "same" if same else ("another shape" if pixels is None else f"{pixels} pixels differ")
            print(f"{name:16} {screen:10} {seconds:5.1f} s  {unused:6} B of stack  {verdict}")
        for line in device.device.lines:
            if any(mark in line for mark in ("never used", "heap", "WARN", "ERROR", " W (", " E (")) or line[:2] in ("W ", "E "):
                print("log:", line)
    else:
        for name, screen, seconds in runs[0].steps:
            print(f"{name:16} {screen:10} {seconds:5.1f} s")
    where = "the device and the simulator" if options.port else "the simulator alone"
    print(f"{'FAILED' if failed else 'passed'} on {where}")
    return failed


if __name__ == "__main__":
    sys.exit(main())
