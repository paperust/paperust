#!/usr/bin/env python3
"""A client of the remote API of Paperust (docs/REMOTE.md): drives a device that runs the remote
image, or the simulator with `--remote PORT`, from a script or a test.

    from paperust_remote import Device
    device = Device("http://10.0.0.7:8080", "K7Q2M9XD")
    device.input("down, confirm")
    device.wait_idle()
    device.frame_image().save("shown.png")

Only the standard library is needed; `frame_image` and `show_image` need Pillow.
"""

import json
import urllib.error
import urllib.parse
import urllib.request
import uuid


class ApiError(Exception):
    """An answer other than success: `status` and the device's `text`."""

    def __init__(self, status, text):
        super().__init__(f"{status}: {text}")
        self.status = status
        self.text = text


class Frame:
    """A frame of the panel as `/api/frame?format=raw` gives it: the panel's native layout, one
    bit a pixel, most significant first, a cleared bit black; a grayscale frame has three planes
    (black and white, then the least and most significant gray)."""

    def __init__(self, data, headers):
        self.data = data
        self.seq = int(headers["X-Paperust-Seq"])
        self.width = int(headers["X-Paperust-Width"])
        self.height = int(headers["X-Paperust-Height"])
        self.gray = headers["X-Paperust-Gray"] == "1"
        self.refresh = headers["X-Paperust-Refresh"]
        self.orientation = headers["X-Paperust-Orientation"]


class Device:
    def __init__(self, url, code, timeout=40):
        self.url = url.rstrip("/")
        self.code = code
        self.timeout = timeout

    def request(self, method, path, query=None, body=None, content_type=None):
        """The status, the headers and the body of an answer; 204 (a wait out of time) is kept."""
        url = self.url + path + ("?" + urllib.parse.urlencode(query) if query else "")
        headers = {"X-Paperust-Code": self.code}
        if content_type:
            headers["Content-Type"] = content_type
        request = urllib.request.Request(url, data=body, method=method, headers=headers)
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as answer:
                return answer.status, dict(answer.headers), answer.read()
        except urllib.error.HTTPError as error:
            raise ApiError(
                error.code, error.read().decode("utf-8", "replace")
            ) from None

    def json(self, method, path, query=None, form=None):
        body = (
            urllib.parse.urlencode(form).encode()
            if form is not None
            else (b"" if method == "POST" else None)
        )
        status, _, data = self.request(
            method,
            path,
            query,
            body,
            "application/x-www-form-urlencoded" if body is not None else None,
        )
        return json.loads(data) if status == 200 or status == 202 else None

    # --- Both modes ---

    def status(self):
        return self.json("GET", "/api/status")

    def frame(self, after=None, wait_ms=None):
        """The frame shown last as a `Frame`, or the next one after `after` within `wait_ms`
        (None when none came)."""
        query = {"format": "raw"}
        if after is not None:
            query["after"] = after
        if wait_ms is not None:
            query["wait"] = wait_ms
        status, headers, data = self._frame(query, wait_ms)
        return Frame(data, headers) if status == 200 else None

    def frame_bytes(self, fmt="png"):
        """The frame as the reader holds the screen: `png` or `pgm`; or `raw` or `rle`."""
        status, _, data = self._frame({"format": fmt})
        if status != 200:
            raise ApiError(status, "no frame came")
        return data

    def _frame(self, query, wait_ms=None):
        """`GET /api/frame` with `query`. A device that keeps frames only while a client watches
        (the C3 mirror) answers 410 for a frame shown before anyone watched; that request started
        the watch, so it is tried once more for the next frame, within `wait_ms` (10 s by
        default)."""
        try:
            return self.request("GET", "/api/frame", query)
        except ApiError as error:
            if error.status != 410 or "after" in query:
                raise
        seq = self.status()["frame"]["seq"]
        retry = dict(query, after=seq, wait=wait_ms if wait_ms is not None else 10000)
        return self.request("GET", "/api/frame", retry)

    def frame_image(self):
        """The frame as a Pillow image, as the reader holds the screen. A device that sends its
        frames only raw or in PackBits (the C3) gives the black-and-white plane of a frame held
        in portrait."""
        import io

        from PIL import Image

        try:
            return Image.open(io.BytesIO(self.frame_bytes("png")))
        except ApiError as error:
            if error.status != 415:
                raise
        frame = self.frame()
        if frame is None or frame.orientation != "portrait":
            raise ApiError(415, "only a frame held in portrait is turned here; ask for raw")
        plane = (frame.width + 7) // 8 * frame.height
        panel = Image.frombytes("1", (frame.width, frame.height), frame.data[:plane])
        # The way back of `show_image`.
        return panel.transpose(Image.Transpose.ROTATE_270)

    def watch(self):
        """Starts the watch of a device that keeps frames only while a client watches (the C3
        mirror): the frames shown from now on are kept. Harmless on any other device."""
        try:
            self.request("GET", "/api/frame", {"format": "raw"})
        except ApiError as error:
            if error.status not in (404, 410):
                raise

    def set_mode(self, mode):
        """`remote` or `display`: kept in remote.txt, and the device restarts into it."""
        return self.json("POST", "/api/mode", form={"mode": mode})

    def restart(self):
        return self.json("POST", "/api/restart")

    # --- Remote mode ---

    def input(self, script):
        """Queues input in the language of the simulator's `--script`: `up`, `power-hold`,
        `down-repeat:3`, `tap:X:Y` (portrait), `swipe-left`... Returns the events queued."""
        return self.json("POST", "/api/input", form={"events": script})["queued"]

    def wait_idle(self, wait_ms=10000):
        """Waits until the reader took all the input and rests; the answer, or None when it did
        not within `wait_ms`."""
        return self.json("GET", "/api/idle", {"wait": wait_ms})

    def press(self, script, wait_ms=10000):
        """`input`, then `wait_idle`: the frame shown is the answer to the input."""
        self.input(script)
        return self.wait_idle(wait_ms)

    def wake(self):
        return self.json("POST", "/api/wake")

    # --- Display mode ---

    def show(
        self, frame, gray=False, refresh="full", orientation="portrait", packed=False
    ):
        """Shows `frame`, bytes in the panel's layout (see `Frame`), PackBits when `packed`."""
        boundary = uuid.uuid4().hex
        body = (
            (
                f'--{boundary}\r\nContent-Disposition: form-data; name="frame"; filename="frame"\r\n'
                "Content-Type: application/octet-stream\r\n\r\n"
            ).encode()
            + bytes(frame)
            + f"\r\n--{boundary}--\r\n".encode()
        )
        query = {
            "format": "rle" if packed else "raw",
            "gray": int(gray),
            "refresh": refresh,
            "orientation": orientation,
        }
        status, _, data = self.request(
            "POST",
            "/api/display",
            query,
            body,
            f"multipart/form-data; boundary={boundary}",
        )
        return json.loads(data)

    def show_image(self, image, refresh="full"):
        """Shows a Pillow image in black and white, fitted to the screen held in portrait."""
        from PIL import Image

        width, height = self.status()["frame"]["panel"]
        picture = image.convert("L")
        picture.thumbnail((height, width))
        canvas = Image.new("L", (height, width), 255)
        canvas.paste(
            picture, ((height - picture.width) // 2, (width - picture.height) // 2)
        )
        # Portrait: the panel's x runs down the screen, its y from the right edge to the left.
        panel = canvas.transpose(Image.Transpose.ROTATE_90).convert("1")
        # Pillow's mode 1 packs a row most significant bit first, 1 white: the panel's layout.
        return self.show(panel.tobytes(), refresh=refresh)

    def events(self, after=0, wait_ms=None):
        """The buttons pressed on the device since the `after`th: (next, names)."""
        query = {"after": after}
        if wait_ms is not None:
            query["wait"] = wait_ms
        status, _, data = self.request("GET", "/api/events", query)
        if status != 200:
            return after, []
        answer = json.loads(data)
        return answer["next"], answer["events"]


def unpack_bits(code, length):
    """PackBits, as `format=rle` sends frames."""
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
    return bytes(out[:length])
