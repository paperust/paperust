#!/usr/bin/env python3
"""The device check over the USB cable (docs/CABLE.md): runs scenarios on the simulator's test
image and, with `--port`, on a device with the test image at the same time; compares their frames
and files and looks through the log of the device.

    python3 tools/cable/check.py --board x4pro --sim target/debug/paperust-sim [--port /dev/cu.usbmodem1101] [--scenario all]

`just cable-check` builds the simulator and runs it. The frames go to OUT/<scenario>/<sim or
device>/, the log of the device to OUT/<scenario>/device.log. It fails when a step fails, a frame differs or the log shows a
panic.
"""

import argparse
import io
import os
import re
import shutil
import sys
import tempfile
import threading
import time
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import features  # noqa: E402
from paperust_cable import Cable, CableError, Port, Simulator  # noqa: E402

# 2026-12-20 12:00:00 UTC.
UTC = 1797768000
SETTINGS = b"language=English\n"
PICTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "pictures")
# The least of the stack of the main task, and of a thread that logs its own, that must stay unused.
STACK_LEFT = 2048
THREAD_STACK = re.compile(r"(\d+) B of .*stack never used")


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

    def __init__(self, name, port, out, scenario, log=None):
        self.name = name
        self.scenario = scenario
        self.out = os.path.join(out, name)
        shutil.rmtree(self.out, ignore_errors=True)
        os.makedirs(self.out)
        self.device = Cable(port, log)
        self.frames = []
        self.files = []
        # Of each press by its name: the screen, the seconds, the stack never used.
        self.steps = {}
        self.error = None
        self.finished = False

    def shot(self, name, compare=True):
        """Keeps the frame shown now under `name`; without `compare` it may differ."""
        frame = self.device.frame()
        self.frames.append((name, frame, compare))
        frame.save(os.path.join(self.out, f"{len(self.frames):02}-{name}.png"))

    def file(self, name, path):
        """Keeps a file the reader made, to be compared as a frame is."""
        self.files.append((name, self.device.get(path)))

    def press(self, name, expected, script, compare=True):
        """Presses, waits until the reader rests on the screen `expected` (None: on any), keeps the
        frame."""
        self.device.watch()
        began = time.monotonic()
        _, screen = self.device.press(script, 60)
        seconds = time.monotonic() - began
        self.shot(name, compare)
        self.steps[name] = (screen, seconds, self.device.status()["heap"]["stack_unused"])
        assert expected in (None, screen), f"{name}: the screen {screen}, not {expected}"

    def ready(self):
        """After a start: the battery and the time of the check, and the first screen."""
        self.device.hello()
        self.device.pretend(80, UTC)
        self.device.watch()
        self.device.wait_idle(60)

    def run(self):
        try:
            self.start()
            self.scenario(self)
            self.finish()
            self.finished = True
        except Exception as error:  # noqa: BLE001 - whatever stops a run fails the check
            self.error = f"{type(error).__name__}: {error}"
        finally:
            self.device.close()

    def start(self):
        """An empty card, and how much the least of the heap and the stack is told from."""
        self.device.hello()
        # The folder of the test image alone: the card of the owner is out of its reach.
        self.device.clear()
        assert "book" not in " ".join(self.device.list()).lower(), "the card is not empty"
        self.ready()
        status = self.device.status()
        # The rows of the book menu before the notes, the links and the chapters: the front light has two.
        self.menu_rows = 9 if status["board"] == "x4pro" else 7
        print(f"{self.name}: {status['board']} {status['image']} {status['version']}, heap {status['heap']}")

    def finish(self):
        heap = self.device.status()["heap"]
        print(f"{self.name}: heap {heap}")
        # The mark starts anew with every start, so each step has its own; the simulator has none.
        unused = min(unused for _, _, unused in self.steps.values())
        assert self.name == "sim" or unused >= STACK_LEFT, f"only {unused} B of the stack were never used"


def basics(run):
    """The screens, the first pages, a restart and a sleep."""
    device = run.device
    for path, data in BOOKS.items():
        device.put(path, data)
        assert device.get(path) == data, f"{path} came back changed"
    device.put("/.config/paperust/settings.txt", SETTINGS)
    device.restart()
    run.ready()

    # Up, Down and Power do it all on every board.
    run.press("settings", "settings", "up")
    run.press("group", "settings", "power")
    run.press("list", "settings", "down, power")
    run.press("home", "home", "back, back, back")
    run.press("library", "library", "down")
    run.press("epub", "reader", "power")
    for page in range(1, 6):
        run.press(f"epub-page-{page}", "reader", "down")
    run.press("epub-back", "reader", "up")
    run.press("menu", "book menu", "power")
    # From the first of the three chapters round to "Continue reading", then "Library".
    run.press("library-again", "library", "down, down, down, down, power")
    run.press("text", "reader", "down, power")
    run.press("text-page", "reader", "down")
    run.press("text-menu", "book menu", "power")
    run.press("library-third", "library", "down, power")
    run.press("cyrillic", "reader", "down, power")

    # A restart goes back to where the reader was; a sleep is one too.
    device.restart()
    run.ready()
    run.press("after-restart", "reader", "down")
    device.sleep(3)
    run.ready()
    run.press("after-sleep", "reader", "down")
    # A folder is told from a file.
    device.put("/Shelf/inside.txt", text_book("A book in a folder.", 20))
    run.press("last-menu", "book menu", "power")
    run.press("library-folder", "library", "down, power")
    run.press("folder", "library", "down, power")
    run.press("folder-text", "reader", "down, power")


SCENARIOS = {scenario.__name__: scenario for scenario in [basics, *features.SCENARIOS]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--board", default="x4pro")
    parser.add_argument("--sim", required=True, help="the simulator's binary")
    parser.add_argument("--port", help="the USB port of a device with the test image")
    parser.add_argument("--out", default="out/cable")
    parser.add_argument("--scenario", default="basics", help=f"one of {', '.join(SCENARIOS)}, several with commas, or all")
    options = parser.parse_args()
    if options.port == "":
        parser.error("--port is empty")
    names = list(SCENARIOS) if options.scenario == "all" else options.scenario.split(",")
    if unknown := set(names) - set(SCENARIOS):
        parser.error(f"no scenario {', '.join(sorted(unknown))}")
    results = {name: check(options, name) for name in names}
    where = "the device and the simulator" if options.port else "the simulator alone"
    for name, failed in results.items():
        print(f"{name}: {'FAILED' if failed else 'passed'} on {where}")
    return any(results.values())


def check(options, name):
    """Runs one scenario on the simulator and on the device; true when it failed."""
    out = os.path.join(options.out, name)
    os.makedirs(out, exist_ok=True)
    scenario = SCENARIOS[name]
    failed = False
    with tempfile.TemporaryDirectory() as card, open(os.path.join(out, "device.log"), "w") as log:
        runs = []
        version = []
        if options.port:
            device = Run("device", Port(options.port), out, scenario, log)
            runs.append(device)
            # The library shows the version of the image: the simulator shows the device's.
            try:
                device.device.hello()
                version = ["--image-version", device.device.status()["version"]]
            except CableError as error:
                device.device.close()
                print(f"device: FAILED: {error}")
                return True
        runs.insert(0, Run("sim", Simulator(options.sim, options.board, card, *version), out, scenario))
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
        failed |= [name for name, _, _ in sim.frames] != [name for name, _, _ in device.frames]
        for (name, expected, compare), (_, shown, _) in zip(sim.frames, device.frames):
            pixels = shown.differs(expected)
            verdict = "same" if pixels == 0 else ("another shape" if pixels is None else f"{pixels} pixels differ")
            if compare:
                failed |= pixels != 0
            else:
                verdict = "not compared"
            screen, seconds, unused = device.steps.get(name, ("", 0, 0))
            print(f"{name:24} {screen:10} {seconds:5.1f} s  {unused:6} B of stack  {verdict}")
        failed |= len(sim.files) != len(device.files)
        for (name, expected), (_, made) in zip(sim.files, device.files):
            failed |= made != expected
            print(f"{name:24} a file of {len(made)} bytes, {'same' if made == expected else 'another'}")
        for line in device.device.lines:
            if (left := THREAD_STACK.search(line)) and int(left[1]) < STACK_LEFT:
                print("device: too little stack:", line)
                failed = True
            if any(mark in line for mark in ("never used", "WARN", "ERROR", " W (", " E (")) or line[:2] in ("W ", "E "):
                print("log:", line)
    else:
        for name, (screen, seconds, _) in runs[0].steps.items():
            print(f"{name:24} {screen:10} {seconds:5.1f} s")
        for name, made in runs[0].files:
            print(f"{name:24} a file of {len(made)} bytes")
    return failed


if __name__ == "__main__":
    sys.exit(main())
