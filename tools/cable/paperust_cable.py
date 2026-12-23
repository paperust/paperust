#!/usr/bin/env python3
"""A client of the test image of Paperust (docs/CABLE.md): drives a device over its USB cable, or
the simulator with `--cable`, from a script or a test.

    from paperust_cable import Cable, Port, Simulator
    with Cable(Port("/dev/cu.usbmodem1101")) as device:
        device.hello()
        device.press("down, confirm")
        device.frame().save("shown.png")

Only the standard library is needed.
"""

import base64
import binascii
import json
import os
import queue
import re
import select
import struct
import subprocess
import termios
import threading
import time
import zlib

PIECE = 768
# What a device writes to its log when it fails: the panic of Rust and of ESP-IDF, the watchdogs.
FAILURES = re.compile(
    r"panicked at|Guru Meditation|abort\(\) was called|Backtrace:|task_wdt|Stack canary|"
    r"stack overflow|assert failed|CORRUPT HEAP|Brownout"
)


class CableError(Exception):
    """The device refused a request, or did not answer."""


class Refused(CableError):
    """The device answered `error`."""


def framed(text):
    return "@%s*%08x" % (text, zlib.crc32(text.encode()))


def unframed(line):
    line = line.rstrip()
    if not line.startswith("@") or line[-9:-8] != "*":
        return None
    text = line[1:-9]
    try:
        right = int(line[-8:], 16) == zlib.crc32(text.encode())
    except ValueError:
        return None
    return text if right else None


class Port:
    """The USB Serial/JTAG port of a device. It goes away while the device sleeps or restarts, and
    is opened again when it is back."""

    def __init__(self, path):
        self.path = path
        self.fd = None
        self.lock = threading.Lock()

    def _open(self):
        fd = os.open(self.path, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
        try:
            mode = termios.tcgetattr(fd)
            mode[0] = mode[1] = mode[3] = 0
            # Without HUPCL: the drop of the control lines at a close could reset the chip.
            mode[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
            mode[6][termios.VMIN] = mode[6][termios.VTIME] = 0
            termios.tcsetattr(fd, termios.TCSANOW, mode)
        except (termios.error, OSError):
            os.close(fd)
            raise
        return fd

    def read(self):
        """The bytes that came within a moment."""
        with self.lock:
            if self.fd is None:
                try:
                    self.fd = self._open()
                except (termios.error, OSError):
                    pass
            fd = self.fd
        if fd is None:
            time.sleep(0.1)
            return b""
        try:
            if not select.select([fd], [], [], 0.1)[0]:
                if not os.path.exists(self.path):
                    self._lost(fd)
                return b""
            data = os.read(fd, 4096)
            if not data:
                raise OSError("the port is gone")
            return data
        except BlockingIOError:
            return b""
        except (OSError, ValueError):
            self._lost(fd)
            return b""

    def _lost(self, fd):
        with self.lock:
            if self.fd == fd:
                self.fd = None
                try:
                    os.close(fd)
                except OSError:
                    pass

    def write(self, data):
        deadline = time.monotonic() + 2
        while data and time.monotonic() < deadline:
            with self.lock:
                if self.fd is None:
                    return
                try:
                    data = data[os.write(self.fd, data) :]
                    continue
                except BlockingIOError:
                    pass
                except OSError:
                    return
            time.sleep(0.005)

    def close(self):
        with self.lock:
            if self.fd is not None:
                os.close(self.fd)
                self.fd = None


class Simulator:
    """The simulator running the test image on the card `sd`."""

    def __init__(self, program, board, sd, *arguments):
        self.child = subprocess.Popen(
            [program, "--board", board, "--sd", sd, "--cable", *arguments],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
        )

    def read(self):
        out = self.child.stdout.fileno()
        if not select.select([out], [], [], 0.1)[0]:
            return b""
        data = os.read(out, 4096)
        if not data:
            time.sleep(0.1)
        return data

    def write(self, data):
        try:
            self.child.stdin.write(data)
            self.child.stdin.flush()
        except (BrokenPipeError, ValueError):
            pass

    def close(self):
        try:
            self.child.stdin.close()
        except BrokenPipeError:
            pass
        try:
            self.child.wait(10)
        except subprocess.TimeoutExpired:
            self.child.kill()
            self.child.wait()
        self.child.stdout.close()


class Frame:
    """A frame of the panel in its native layout, one bit a pixel, most significant first, a cleared
    bit black; a grayscale frame has three planes (black and white, then the least and most
    significant gray)."""

    def __init__(self, words, packed):
        self.seq, self.width, self.height = (int(word) for word in words[:3])
        self.gray = words[3] == "1"
        self.refresh, self.orientation = words[6].lower(), words[7]
        self.plane = (self.width + 7) // 8 * self.height
        self.data = unpack_bits(packed, self.plane * (3 if self.gray else 1))

    def rows(self):
        """The black-and-white plane as the reader holds the screen, a byte a pixel."""
        stride = (self.width + 7) // 8

        def pixel(x, y):
            return 255 if self.data[y * stride + x // 8] >> (7 - x % 8) & 1 else 0

        w, h = self.width, self.height
        at = {
            "Portrait": (h, w, lambda x, y: (y, h - 1 - x)),
            "PortraitInverted": (h, w, lambda x, y: (w - 1 - y, x)),
            "LandscapeClockwise": (w, h, lambda x, y: (w - 1 - x, h - 1 - y)),
            "LandscapeCounterClockwise": (w, h, lambda x, y: (x, y)),
        }
        across, down, to_panel = at[self.orientation]
        return [bytes(pixel(*to_panel(x, y)) for x in range(across)) for y in range(down)]

    def save(self, path):
        """Writes the black-and-white plane as a PNG."""
        rows = self.rows()

        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

        with open(path, "wb") as png:
            png.write(b"\x89PNG\r\n\x1a\n")
            png.write(chunk(b"IHDR", struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 0, 0, 0, 0)))
            png.write(chunk(b"IDAT", zlib.compress(b"".join(b"\0" + row for row in rows))))
            png.write(chunk(b"IEND", b""))

    def differs(self, other):
        """The pixels of all planes that differ from `other`; None when the shape does."""
        shape = lambda frame: (frame.width, frame.height, frame.gray, frame.orientation)  # noqa: E731
        if shape(self) != shape(other):
            return None
        return (int.from_bytes(self.data, "big") ^ int.from_bytes(other.data, "big")).bit_count()


class Cable:
    def __init__(self, port, log=None):
        """`log`: a file object the log of the device is copied to."""
        self.port = port
        self.copy = log
        self.lines = []
        self.failures = []
        self.answers = queue.Queue()
        # Ids of an earlier client never come back.
        self.prefix = binascii.hexlify(os.urandom(3)).decode()
        self.count = 0
        self.asleep = None
        self.open = True
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        self.open = False
        self.reader.join(2)
        self.port.close()

    def _read(self):
        rest = b""
        while self.open:
            rest += self.port.read()
            *lines, rest = rest.split(b"\n")
            for line in lines:
                self._line(line.decode("utf-8", "replace").rstrip("\r"))

    def _line(self, line):
        text = unframed(line)
        if text is not None:
            if text.startswith("- sleep "):
                self.asleep = int(text.split()[2])
            else:
                self.answers.put(text)
        elif line:
            line = re.sub(r"\x1b\[[0-9;]*m", "", line)
            self.lines.append(line)
            if self.copy:
                self.copy.write(line + "\n")
                self.copy.flush()
            if FAILURES.search(line):
                self.failures.append(line)

    # --- Requests ---

    def request(self, verb, *arguments, wait=3.0, tries=4):
        """The data lines and the text of the answer. A request without an answer goes again under
        the same id, which the device carries out only once."""
        self.count += 1
        name = f"{self.prefix}{self.count}"
        line = framed(" ".join([name, verb, *(str(argument) for argument in arguments)]))
        for _ in range(tries):
            self.port.write(line.encode() + b"\n")
            deadline = time.monotonic() + wait
            data = {}
            while (left := deadline - time.monotonic()) > 0:
                try:
                    text = self.answers.get(timeout=min(left, 0.5))
                except queue.Empty:
                    if verb == "idle" and self.asleep is not None:
                        raise CableError("the device fell asleep") from None
                    continue
                got, _, rest = text.partition(" ")
                if got != name:
                    continue
                kind, _, rest = rest.partition(" ")
                if kind == "data":
                    data[len(data)] = rest
                elif kind == "ok":
                    return list(data.values()), rest
                else:
                    raise Refused(f"{verb}: {rest}")
        raise CableError(f"no answer to {verb}")

    def hello(self, wait=40):
        """Waits until the test image answers, after a start or a wake."""
        deadline = time.monotonic() + wait
        while True:
            try:
                answer = self.request("hello", wait=0.5, tries=1)[1]
                if not answer.startswith("paperust-cable-protocol 1"):
                    raise CableError(f"another protocol: {answer}")
                self.asleep = None
                return answer
            except Refused:
                raise
            except CableError:
                if time.monotonic() > deadline:
                    raise CableError("the test image does not answer") from None

    def status(self):
        """The state of the device: that of `/api/status` (docs/REMOTE.md), and its `screen`."""
        answer = json.loads(self.request("status")[1])
        return {**answer["status"], "screen": answer["screen"]}

    def input(self, script):
        """Queues input in the language of the simulator's `--script`."""
        return int(self.request("input", script)[1])

    def wait_idle(self, seconds=30):
        """Waits until the reader took all the input and rests: (frame number, screen)."""
        # The device takes the same id again as the same wait.
        answer = self.request("idle", int(seconds * 1000), wait=3, tries=int(seconds / 3) + 3)[1]
        seq, _, screen = answer.partition(" ")
        return int(seq), screen

    def press(self, script, seconds=30):
        self.input(script)
        return self.wait_idle(seconds)

    def watch(self):
        """The frames of the next 10 minutes are kept (a board short of memory keeps none else)."""
        self.request("watch")

    def frame(self):
        for _ in range(4):
            data, answer = self.request("frame")
            words = answer.split()
            packed = self._joined(data)
            if packed is not None and len(packed) == int(words[4]) and zlib.crc32(packed) == int(words[5], 16):
                return Frame(words, packed)
        raise CableError("a frame came damaged")

    @staticmethod
    def _joined(data):
        """The pieces put together; None when one is missing."""
        out = b""
        for line in data:
            at, _, piece = line.partition(" ")
            if int(at) != len(out):
                return None
            out += base64.b64decode(piece)
        return out

    def awake(self, on):
        """Whether the device stays awake without input, as it does from a start on."""
        self.request("awake", int(on))

    def wake_after(self, seconds):
        """The timer that ends a sleep; 0: only Power does."""
        self.request("wake", seconds)

    def pretend(self, battery=None, utc=None):
        """The battery and the time the application is told, so that its screens do not depend on
        them. `pretend_no` ends it."""
        self.request("pretend", "none" if battery is None else battery, *([] if utc is None else [utc]))

    def pretend_no(self):
        self.request("pretend", "no")

    def restart(self):
        return self._started_anew("restart")

    def clear(self):
        """Empties the test card, by a restart: the files open now cannot be deleted."""
        return self._started_anew("clear")

    def _started_anew(self, verb):
        self.request(verb)
        time.sleep(1)
        return self.hello()

    def sleep(self, seconds=3):
        """Puts the device to sleep by its Power button, and waits until the timer woke it."""
        self.wake_after(seconds)
        self.asleep = None
        self.input("power-hold")
        deadline = time.monotonic() + 20
        while self.asleep is None:
            if time.monotonic() > deadline:
                raise CableError("the device did not go to sleep")
            time.sleep(0.05)
        time.sleep(seconds)
        return self.hello()

    # --- Files of the test card ---

    @staticmethod
    def _path(path):
        return base64.b64encode(path.encode()).decode()

    def put(self, path, data):
        self.request("put", self._path(path))
        for at in range(0, len(data), PIECE):
            self.request("piece", at, base64.b64encode(data[at : at + PIECE]).decode())
        size = int(self.request("end", wait=10)[1])
        if size != len(data):
            raise CableError(f"{path}: {size} of {len(data)} bytes")

    def get(self, path):
        out = b""
        while True:
            data, size = self.request("get", self._path(path), len(out))
            # A damaged piece leaves a gap: what is before it stays.
            for line in data:
                at, _, piece = line.partition(" ")
                if int(at) == len(out):
                    out += base64.b64decode(piece)
            if len(out) >= int(size):
                return out

    def list(self, path="/"):
        """The names in a folder: {name: size, or None for a folder}."""
        for _ in range(4):
            data, count = self.request("list", self._path(path), wait=10)
            if len(data) == int(count):
                break
        else:
            raise CableError(f"the names in {path} came damaged")
        names = {}
        for line in data:
            kind, size, name = line.split()
            names[base64.b64decode(name).decode()] = None if kind == "d" else int(size)
        return names

    def remove(self, path):
        self.request("remove", self._path(path), wait=20)


def unpack_bits(code, length):
    """PackBits."""
    out = bytearray()
    at = 0
    while at < len(code) and len(out) < length:
        n = code[at]
        at += 1
        if n < 128:
            out += code[at : at + n + 1]
            at += n + 1
        elif n > 128:
            out += bytes([code[at]]) * (257 - n)
            at += 1
    if len(out) != length:
        raise CableError(f"a frame of {len(out)} bytes, not {length}")
    return bytes(out)
