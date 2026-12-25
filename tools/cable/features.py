"""The other scenarios of the device check (docs/CABLE.md): every book format, the reading settings,
the functions of the book menu, the custom sleep image and the import of the PapyriX settings.

The books and pictures are those of the tests: of paperust-formats and paperust-image, the siblings
of this repository (`PAPERUST_FORMATS_DIR` and `PAPERUST_IMAGE_DIR` give other places).
"""

import io
import os
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
APP = os.path.join(ROOT, "crates", "paperust-app", "testdata")
SETTINGS = "/.config/paperust/settings.txt"

# A book of paperust-formats, the presses after its first page, and the chapter of the page it is
# left on (the book menu opens on it), None in a book without chapters.
BOOKS = [
    ("features.md", ["down", "down"], 3),
    ("images.epub", ["down", "down", "down-hold", "down"], 2),
    ("images.fb2", ["down", "down", "down"], 0),
    ("reference.epub", ["down", "down-hold", "down"], 1),
    ("reference.fb2", ["down-hold", "down"], 1),
    ("reference.html", ["down", "down-hold"], 1),
    ("reference.md", ["down", "down-hold"], 1),
    ("reference.txt.zip", ["down", "down"], None),
    ("scripts.fb2", ["down", "down-hold", "down-hold", "down-hold", "down-hold"], 4),
]
# Books that are damaged or made to exhaust the reader: they open as far as they can or show why not.
HOSTILE = ["bomb.epub", "garbage.fb2", "huge-css.epub", "laughs.fb2", "truncated.epub", "utf16le.txt"]

# The settings a page is shown with, one start each.
LOOKS = {
    "large": "font_size=Large\nalignment=Left\nline_spacing=Wide\nindent=None\nhyphenation=Off\nmargins=Wide\n",
    "small": "font_size=Extra small\nalignment=Justified\nline_spacing=Tight\nmargins=Narrow\n",
    "smoothing": "text_smoothing=On\n",
    "clockwise": "orientation=Landscape CW\n",
    "counterclockwise": "orientation=Landscape CCW\ntext_smoothing=On\n",
    "inverted": "orientation=Inverted\n",
    "dark": "theme=Dark\n",
    "card-font": "font_size=Medium\nreader_font_medium=Card\n",
}

STYLES = """p { text-indent: 1em } .middle { text-align: center; text-indent: 0 } .right { text-align: right }
.big { font-size: 150% } .small { font-variant: small-caps } .far { margin-top: 2em; line-height: 1.6 }"""
PAGE = """<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>x</title><link rel="stylesheet" href="s.css"/></head><body>%s</body></html>"""
TEXT = "The quick brown fox jumps over the lazy dog, and an extraordinarily long explanation follows. "


def book():
    """A book without headings, so that its menu opens on the first row: styles, a table, a note, a
    link into the book and one out of it, and a cover."""
    first = f"""<p>Words with a note<a epub:type="noteref" href="#n1">1</a>, a
<a href="second.xhtml#there">link to the second part</a> and an <a href="https://example.org/">address</a>.</p>
<p class="middle">In the <span class="big">middle</span></p><p class="right">to the <span class="small">Right Side</span></p>
<p class="far">H<sub>2</sub>O and E = mc<sup>2</sup>. {TEXT}</p>
<table><tr><th>Name</th><th>Pages</th><th>Year</th></tr><tr><td>One</td><td>120</td><td>1901</td></tr>
<tr><td colspan="2">Two columns</td><td>1902</td></tr></table>{f"<p>{TEXT * 2}</p>" * 12}
<aside epub:type="footnote" id="n1"><p>The text of the note, with <b>bold</b> words.</p></aside>"""
    second = f'<p>{TEXT}</p><p id="there">The zebra is here.</p>' + f"<p>{TEXT * 2}</p>" * 30
    package = """<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">features</dc:identifier>
<dc:title>Features</dc:title><dc:creator>Paperust</dc:creator><dc:language>en</dc:language></metadata><manifest>
<item id="a" href="first.xhtml" media-type="application/xhtml+xml"/><item id="b" href="second.xhtml" media-type="application/xhtml+xml"/>
<item id="s" href="s.css" media-type="text/css"/><item id="c" href="c.jpg" media-type="image/jpeg" properties="cover-image"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"""
    container = """<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for name, text in [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", container),
            ("book.opf", package),
            ("first.xhtml", PAGE % first),
            ("second.xhtml", PAGE % second),
            ("s.css", STYLES),
            ("c.jpg", read("PAPERUST_IMAGE_DIR", "paperust-image", "testdata", "images", "jpeg_progressive.jpg")),
        ]:
            info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED if name == "mimetype" else zipfile.ZIP_DEFLATED
            made.writestr(info, text)
    return out.getvalue()


def read(variable, sibling, *path):
    """A file of a sibling repository."""
    folder = os.environ.get(variable) or os.path.join(os.path.dirname(ROOT), sibling)
    with open(os.path.join(folder, *path), "rb") as file:
        return file.read()


def settings(run, text="", language="English"):
    """Starts the reader anew with these settings."""
    run.device.put(SETTINGS, f"v=2\nlanguage={language}\n{text}".encode())
    run.device.restart()
    run.ready()


def repeat(key, count):
    return ", ".join([key] * count)


def formats(run):
    """Every format, a folder in an archive, and what cannot be read."""
    device = run.device
    for name, _, _ in BOOKS:
        device.put(f"/{name}", read("PAPERUST_FORMATS_DIR", "paperust-formats", "testdata", "books", name))
    settings(run)
    run.press("library", "library", "down")
    for name, presses, chapter in BOOKS:
        run.press(name, "reader", "power")
        for at, press in enumerate(presses, 1):
            run.press(f"{name}-{at}", "reader", press)
        run.press(f"{name}-menu", "book menu", "power")
        # Up to "Library", the second row; without chapters the menu opens on the first.
        to_library = "down" if chapter is None else repeat("up", run.menu_rows + chapter - 1)
        run.press(f"after-{name}", "library", f"{to_library}, power")
        run.press(f"next-after-{name}", "library", "down")


def hostile(run):
    device = run.device
    for name in HOSTILE:
        device.clear()
        run.ready()
        device.put(f"/{name}", read("PAPERUST_FORMATS_DIR", "paperust-formats", "testdata", "books", "hostile", name))
        settings(run)
        run.press(f"{name}-listed", "library", "down")
        run.press(f"{name}-opened", None, "power")
        run.press(f"{name}-then", None, "down")


def archive(run):
    device = run.device
    device.clear()
    run.ready()
    device.put("/library.zip", read("PAPERUST_FORMATS_DIR", "paperust-formats", "testdata", "books", "library.zip"))
    settings(run)
    run.press("archive", "library", "down, power")
    run.press("archive-folder", "library", "down, power")
    run.press("archive-up", "library", "power")
    run.press("archive-book", "reader", "down, power")


def looks(run):
    """The same page with other settings, and the interface in Russian."""
    device = run.device
    device.clear()
    run.ready()
    device.put("/features.epub", book())
    with open(os.path.join(APP, "fonts", "reader_small_v1.epdfont"), "rb") as font:
        device.put("/.config/paperust/fonts/Card/regular.epdfont", font.read())
    settings(run)
    run.press("plain", "reader", "down, power")
    for name, text in LOOKS.items():
        settings(run, text)
        run.press(f"{name}-next", "reader", "down")
        run.press(f"{name}-back", "reader", "up")
    settings(run, language="Russian")
    run.press("russian-menu", "book menu", "power")
    run.press("russian-settings", "settings", f"{repeat('up', run.menu_rows)}, power")


def functions(run):
    """The rows of the book menu."""
    device = run.device
    device.clear()
    run.ready()
    device.put("/features.epub", book())
    settings(run)
    run.press("book", "reader", "down, power")
    # The first page has a note and links, whose rows come before those of the two parts.
    run.press("menu", "book menu", "power")
    run.press("note", "note", "up, up, power")
    run.press("note-closed", "reader", "back")
    run.press("links", "links", "power, up, power")
    run.press("link-followed", "reader", "power")
    run.press("menu-return", "book menu", "power")
    run.press("returned", "reader", "up, up, power")
    # The menu opens on the first part, below the notes and the links; the front light of the
    # X4 Pro is passed by neither way.
    run.press("bookmark", "reader", "power, up, up, up, up, power")
    run.press("menu-bookmark", "book menu", "power")
    run.press("go-to", "go to", "down, down, down, down, down, power")
    run.press("go-to-half", "go to", "down, down, down, down, down")
    run.press("half", "reader", "power")
    # It counts the seconds.
    run.press("statistics", "statistics", "power, down, down, down, down, down, down, power", compare=False)


def search(run):
    """A word typed on the keyboard, its matches, and the next one from the menu."""
    device = run.device
    device.clear()
    run.ready()
    device.put("/features.epub", book())
    settings(run)
    run.press("book", "reader", "down, power")
    run.press("keyboard", "search", "power, up, up, up, power")
    # From "a" to "z", "e" and "b"; holding Up goes to the row above.
    for letter, key, count in [("z", "down", 25), ("e", "up", 21), ("b", "up", 3)]:
        for at in range(0, count, 7):
            device.press(repeat(key, min(7, count - at)))
        run.press(f"typed-{letter}", "search", "power")
    run.press("found", "search", "up-hold, down, down, power")
    run.press("match", "reader", "power")
    run.press("match-menu", "book menu", "power")


def sleeps(run):
    """The covers. What the sleep screen shows is made on the card before the device sleeps: the picture of the
    owner, and the cover of the book."""
    device = run.device
    device.clear()
    run.ready()
    device.put("/features.epub", book())
    for name in ["photo24.bmp", "png_rgb16.png", "jpeg_progressive.jpg"]:
        device.put("/.config/paperust/sleep/image", read("PAPERUST_IMAGE_DIR", "paperust-image", "testdata", "images", name))
        settings(run, "sleep_screen=Custom image\n")
        device.sleep(3)
        run.ready()
        run.file(name, "/.config/paperust/sleep/frame.bmp")
    settings(run, "sleep_screen=Cover\n")
    run.press("book", "reader", "down, power")
    device.sleep(3)
    run.ready()
    # The folder of the only book in the cache; the home screen makes a smaller picture of its own.
    cache = "/.config/paperust/cache"
    folder = next(name for name, size in device.list(cache).items() if size is None)
    run.file("cover", f"{cache}/{folder}/cover.bmp")
    run.press("after-cover", "reader", "down")
    # The home screen with the cover: from the menu, open on the first chapter, to the library.
    run.press("library", "library", f"power, {repeat('up', run.menu_rows - 1)}, power")
    run.press("home", "home", "back")


def imports(run):
    """The first start on the card of PapyriX."""
    device = run.device
    with open(os.path.join(APP, "papyrix", "settings.bin"), "rb") as file:
        device.put("/.papyrix/settings.bin", file.read())
    device.restart()
    run.ready()
    # The first frame is drawn before anyone watches, and the X3 and the X4 keep no such frame.
    run.press("question", "import question", "down, up")
    run.file("settings", SETTINGS)
    run.press("kept", "home", "power")


def game(run):
    """2048: its tiles are random, so its frames are not compared."""
    settings(run)
    run.press("apps", "apps", "down-hold")
    run.press("game", "2048", "power", compare=False)


SCENARIOS = [formats, hostile, archive, looks, functions, search, sleeps, imports, game]
