#!/usr/bin/env python3
"""Differential frame trace of the simulator: runs many scripts (handmade and seeded random walks)
on fresh cards and records, per frame, the status line and a hash of the PGM. See README.md.

usage: golden.py SIM OUTFILE [--only N]

PAPERUST_SIBLINGS is the directory of the sibling checkouts (the test books of
paperust-formats); GOLDEN_PRE_SIM the simulator that leaves the saved state of the firmware
before the positions (default: out/golden/sim-a174f54 of this repository). SIM runs with the file
locking of FatFs in the firmware (tools/fatlock); PAPERUST_FATLOCK=0 turns it off.
"""

import hashlib
import os
import random
import shutil
import subprocess
import sys
import tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def siblings():
    """The directory of the sibling checkouts, found as the justfile finds it."""
    if os.environ.get("PAPERUST_SIBLINGS"):
        return os.environ["PAPERUST_SIBLINGS"]
    common = subprocess.run(["git", "-C", REPO, "rev-parse", "--path-format=absolute", "--git-common-dir"],
                            capture_output=True, text=True, check=True).stdout.strip()
    return os.path.dirname(os.path.dirname(common))


SIB = siblings()
BOOKS = os.path.join(SIB, "paperust-formats/testdata/books")

SETTINGS = {
    "default": None,
    "smooth": "text_smoothing=On\n",
    "dark": "theme=Dark\ntext_smoothing=On\nauto_sleep=5 min\n",
    "clock": "clock_on_battery=Power saving\nsleep_screen=Text\nauto_sleep=5 min\n",
    "land": "orientation=Landscape CW\nfont_size=Large\n",
}

BOARDS = ["x4pro", "x4", "x3"]


def gray_png(width, height):
    """A gray gradient PNG, for a picture of a generated FB2 book."""
    import struct
    import zlib

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    rows = b"".join(b"\0" + bytes((x * 255 // width + y) % 256 for x in range(width)) for y in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def long_fb2():
    """An FB2 book that reaches the rules of the FB2 filler: sections, nested sections without
    text, titles, subtitles, epigraphs, poems, cites, empty lines, emphasis, long paragraphs,
    pictures (shown, tall, missing) and notes."""
    import base64

    rng = random.Random(7)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    body = ["<title><p>Длинная книга</p></title><epigraph><p>" + para(12) + "</p><text-author>Автор</text-author></epigraph>"]
    for c in range(1, 13):
        body.append(f"<section><section><title><p>Глава {c}</p><p>{para(3)}</p></title>")
        for p in range(14):
            if p == 3:
                body.append(f"<subtitle>{para(4)}</subtitle>")
            if p == 5:
                body.append("<poem><stanza>" + "".join(f"<v>{para(6)}</v>" for _ in range(4)) + "</stanza></poem>")
            if p == 7:
                body.append(f"<p>{para(5)} <image l:href=\"#gray.png\"/> {para(5)}</p>")
            if p == 9 and c % 3 == 0:
                body.append('<image l:href="#tall.png"/><image l:href="#nope.png" alt="Нет &amp; нет"/>')
            if p == 10:
                body.append("<empty-line/><cite><p>" + para(20) + "</p></cite><empty-line/>")
            n = 700 if (c, p) == (4, 2) else rng.randint(20, 110)
            text = para(n).split(" ")
            text[1] = f"<emphasis>{text[1]}</emphasis>"
            text[3] = f"<strong>{text[3]}</strong>"
            body.append("<p>" + " ".join(text) + "</p>")
        body.append("</section></section>")
    gray = base64.encodebytes(gray_png(200, 150)).decode()
    tall = base64.encodebytes(gray_png(120, 600)).decode()
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" '
        'xmlns:l="http://www.w3.org/1999/xlink"><description><title-info><book-title>Длинная книга</book-title>'
        "<lang>ru</lang></title-info></description><body>" + "\n".join(body) + "</body>"
        '<body name="notes"><section><p>Примечание</p></section></body>'
        f'<binary id="gray.png" content-type="image/png">{gray}</binary>'
        f'<binary id="tall.png" content-type="image/png">{tall}</binary></FictionBook>'
    )


def cp1251_fb2():
    """reference.fb2 in Windows-1251, its Cyrillic and ASCII only."""
    text = open(os.path.join(BOOKS, "reference.fb2"), encoding="utf-8").read()
    text = text.replace('encoding="utf-8"', 'encoding="windows-1251"')
    text = "".join(ch for ch in text if ch.isascii() or "\u0400" <= ch <= "\u04ff")
    return text.encode("cp1251", errors="ignore")


def make_fb2_card(root, settings):
    """A card of FB2 books only, so that the scripts open them: pictures, an archive, cp1251."""
    books = os.path.join(root, "books")
    os.makedirs(books, exist_ok=True)
    for name in ["images.fb2", "images.fb2.zip", "reference.fb2.zip", "scripts.fb2"]:
        shutil.copy(os.path.join(BOOKS, name), os.path.join(books, name))
    with open(os.path.join(books, "cp1251.fb2"), "wb") as f:
        f.write(cp1251_fb2())
    with open(os.path.join(books, "long.fb2"), "w", encoding="utf-8") as f:
        f.write(long_fb2())
    if settings:
        data = os.path.join(root, ".config/paperust")
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "settings.txt"), "w") as f:
            f.write(settings)


def long_epub():
    """An EPUB book that reaches the rules of the HTML filler: chapters with headings, a table of
    contents with fragments (also to a footnote and to a picture), footnote links, CSS margins,
    alignment and hidden text, lists, quotes, pre, tables, right-to-left text, long paragraphs,
    pictures (shown, tall, missing, too small) and a chapter missing from the archive."""
    import io
    import zipfile

    rng = random.Random(11)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    docs, toc = [], []
    for c in range(1, 11):
        body = [f'<h1 id="c{c}">Глава {c}</h1><p class="lead">{para(8)}</p>']
        for p in range(12):
            if p == 2:
                body.append(f'<p>{para(30)}<a href="notes.xhtml#n{c}" id="r{c}"><sup>{c}</sup></a> {para(10)}</p>')
            if p == 3:
                body.append(f'<blockquote><p>{para(25)}</p></blockquote><ul><li>{para(4)}</li><li>{para(6)}</li></ul>')
            if p == 4:
                body.append(f'<p>{para(12)} <img src="../img/gray.png" id="i{c}"/> {para(12)}</p>')
            if p == 5 and c % 3 == 0:
                body.append('<img src="../img/tall.png"/><img src="../img/nope.png" alt="Нет картинки"/><img src="../img/tiny.png"/>')
            if p == 6:
                body.append(f'<h2 id="s{c}">Раздел {c}.1</h2><pre>code  line\n    indented</pre>')
            if p == 7:
                body.append('<table><tr><td>t</td></tr></table><p dir="rtl">مرحبا بالعالم</p><p class="hide">скрыто</p>')
            n = 700 if (c, p) == (4, 2) else rng.randint(20, 110)
            text = para(n).split(" ")
            text[1] = f"<em>{text[1]}</em>"
            text[3] = f"<b>{text[3]}</b>"
            style = ' style="margin-left:2em"' if p == 9 else ""
            body.append(f"<p{style}>" + " ".join(text) + "</p>")
        docs.append((f"c{c}", "".join(body)))
        toc.append((f"text/c{c}.xhtml", f"Глава {c}"))
        toc.append((f"text/c{c}.xhtml#s{c}", f"Раздел {c}.1"))
        if c == 5:
            docs.append(("gone", ""))
            toc.append(("text/c5.xhtml#i5", "Картинка"))
    notes = "".join(f'<aside id="n{c}"><p><a href="c{c}.xhtml#r{c}">{c}</a> {para(15)}</p></aside>' for c in range(1, 11))
    docs.append(("notes", f"<h1>Примечания</h1>{notes}"))
    toc.append(("text/notes.xhtml", "Примечания"))
    toc.append(("text/notes.xhtml#n3", "Примечание 3"))
    css = "p { margin-bottom: 0.3em } .lead { text-align: center; margin: 1em 2em } h2 { margin-top: 2em } " \
          "blockquote { margin-left: 2em; font-style: italic } .hide { display: none } aside { margin-top: 1em }"
    manifest = "".join(f'<item id="{n}" href="text/{n}.xhtml" media-type="application/xhtml+xml"/>' for n, _ in docs)
    spine = "".join(f'<itemref idref="{n}"/>' for n, _ in docs)
    opf = ('<package><metadata><dc:title>Длинная EPUB</dc:title><dc:language>ru</dc:language></metadata><manifest>'
           f'{manifest}<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>'
           '<item id="css" href="style.css" media-type="text/css"/></manifest>'
           f'<spine>{spine}</spine></package>')
    nav = "".join(f'<li><a href="{h}">{t}</a></li>' for h, t in toc)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>')
        z.writestr("OPS/content.opf", opf)
        z.writestr("OPS/nav.xhtml", f'<html><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>')
        z.writestr("OPS/style.css", css)
        z.writestr("OPS/img/gray.png", gray_png(200, 150))
        z.writestr("OPS/img/tall.png", gray_png(120, 600))
        z.writestr("OPS/img/tiny.png", gray_png(8, 8))
        for name, body in docs:
            if name != "gone":
                z.writestr(f"OPS/text/{name}.xhtml", f'<?xml version="1.0" encoding="utf-8"?><html><head><title>{name}</title>'
                           f'<link rel="stylesheet" href="../style.css"/></head><body>{body}</body></html>')
    return out.getvalue()


def make_epub_card(root, settings):
    """A card of EPUB and HTML books only, so that the scripts open them: pictures, footnotes and
    jumps through the table of contents."""
    books = os.path.join(root, "books")
    os.makedirs(books, exist_ok=True)
    for name in ["images.epub", "reference.epub", "reference.html"]:
        shutil.copy(os.path.join(BOOKS, name), os.path.join(books, name))
    with open(os.path.join(books, "long.epub"), "wb") as f:
        f.write(long_epub())
    if settings:
        data = os.path.join(root, ".config/paperust")
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "settings.txt"), "w") as f:
            f.write(settings)


def many_epub():
    """An EPUB book of many short chapters (40 documents, a table of contents entry each), for a
    restart in the middle of the layout and a settings change far into the book (page cache v2)."""
    import io
    import zipfile

    rng = random.Random(13)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    docs = []
    for c in range(1, 41):
        body = [f"<h1>Глава {c}</h1>"] + [f"<p>{para(rng.randint(40, 140))}</p>" for _ in range(rng.randint(2, 6))]
        docs.append((f"c{c}", "".join(body), f"Глава {c}"))
    manifest = "".join(f'<item id="{n}" href="text/{n}.xhtml" media-type="application/xhtml+xml"/>' for n, _, _ in docs)
    spine = "".join(f'<itemref idref="{n}"/>' for n, _, _ in docs)
    opf = ('<package><metadata><dc:title>Много глав</dc:title><dc:language>ru</dc:language></metadata><manifest>'
           f'{manifest}<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>'
           f'</manifest><spine>{spine}</spine></package>')
    nav = "".join(f'<li><a href="text/{n}.xhtml">{t}</a></li>' for n, _, t in docs)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>')
        z.writestr("OPS/content.opf", opf)
        z.writestr("OPS/nav.xhtml", f'<html><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>')
        for name, body, _ in docs:
            z.writestr(f"OPS/text/{name}.xhtml", f'<?xml version="1.0" encoding="utf-8"?><html><head><title>{name}</title>'
                       f'</head><body>{body}</body></html>')
    return out.getvalue()


def make_many_card(root, settings):
    """The EPUB card with a book of many chapters besides."""
    make_epub_card(root, settings)
    with open(os.path.join(root, "books", "many.epub"), "wb") as f:
        f.write(many_epub())


def notes_epub():
    """An EPUB book with notes (G1): `noteref` links to footnotes in the same document and to
    rear notes of another, one of them long, and a raised number linked to a plain paragraph."""
    import io
    import zipfile

    rng = random.Random(17)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    text, notes = [], []
    for p in range(1, 31):
        ref = f'<a epub:type="noteref" href="notes.xhtml#r{p}"><sup>{p}</sup></a>' if p % 2 else f'<a epub:type="noteref" href="#f{p}">*</a>'
        text.append(f"<p>{para(rng.randint(30, 90))}{ref} {para(rng.randint(10, 40))}</p>")
        if p % 2 == 0:
            text.append(f'<aside epub:type="footnote" id="f{p}"><p>Сноска {p}. {para(8)}</p></aside>')
        else:
            size = 400 if p == 3 else rng.randint(5, 30)
            notes.append(f'<aside epub:type="rearnote" id="r{p}"><p>{p}. {para(size)}</p></aside>')
    text.append('<p>Плоская ссылка<a href="notes.xhtml#plain"><sup>40</sup></a> в конце.</p>')
    notes.append(f'<p id="plain">40. {para(12)}</p>')
    docs = [("text", "<h1>Глава</h1>" + "".join(text)), ("notes", "<h1>Примечания</h1>" + "".join(notes))]
    manifest = "".join(f'<item id="{n}" href="{n}.xhtml" media-type="application/xhtml+xml"/>' for n, _ in docs)
    spine = "".join(f'<itemref idref="{n}"/>' for n, _ in docs)
    opf = ('<package><metadata><dc:title>Сноски</dc:title><dc:language>ru</dc:language></metadata><manifest>'
           f'{manifest}</manifest><spine>{spine}</spine></package>')
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>')
        z.writestr("OPS/content.opf", opf)
        for name, body in docs:
            z.writestr(f"OPS/{name}.xhtml", '<?xml version="1.0" encoding="utf-8"?><html xmlns:epub='
                       f'"http://www.idpf.org/2007/ops"><head><title>{name}</title></head><body>{body}</body></html>')
    return out.getvalue()


def notes_fb2():
    """An FB2 book with notes (G1): links of `type="note"` to the sections of the notes body."""
    rng = random.Random(19)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    text = "".join(f'<p>{para(rng.randint(30, 90))}<a l:href="#n{p}" type="note">{p}</a> {para(20)}</p>' for p in range(1, 31))
    notes = "".join(f'<section id="n{p}"><title><p>{p}</p></title><p>{para(300 if p == 2 else rng.randint(5, 30))}</p></section>'
                    for p in range(1, 31))
    return ('<?xml version="1.0" encoding="utf-8"?>\n<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" '
            'xmlns:l="http://www.w3.org/1999/xlink"><description><title-info><book-title>Сноски</book-title>'
            f'<lang>ru</lang></title-info></description><body><section><title><p>Глава</p></title>{text}</section></body>'
            f'<body name="notes"><title><p>Примечания</p></title>{notes}</body></FictionBook>')


def make_notes_card(root, settings):
    """A card of two books with notes, EPUB and FB2 (G1)."""
    books = os.path.join(root, "books")
    os.makedirs(books, exist_ok=True)
    with open(os.path.join(books, "notes.epub"), "wb") as f:
        f.write(notes_epub())
    with open(os.path.join(books, "notes.fb2"), "w") as f:
        f.write(notes_fb2())
    if settings:
        data = os.path.join(root, ".config/paperust")
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "settings.txt"), "w") as f:
            f.write(settings)


def links_epub():
    """An EPUB book with links (G3): a contents document that links to the start of a chapter, to
    a section deep in a chapter far past the pages laid out at first, out of the book and to an id
    nowhere; chapters that link back to the contents at their start and after that section."""
    import io
    import zipfile

    rng = random.Random(23)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    back = '<p><a href="contents.xhtml">К оглавлению</a></p>'
    contents = ('<h1>Оглавление</h1><p><a href="c1.xhtml">Глава 1</a></p><p><a href="c9.xhtml#s3">Глава 9, раздел 3</a></p>'
                '<p><a href="https://example.org/книга">Сайт книги</a></p><p><a href="c2.xhtml#nowhere">Никуда</a></p>')
    docs = [("contents", contents)]
    for c in range(1, 11):
        body = [f"<h1>Глава {c}</h1>", back]
        for s in range(1, 5):
            body.append(f'<h2 id="s{s}">Раздел {s}</h2>' + (back if s == 3 else ""))
            body.extend(f"<p>{para(rng.randint(40, 90))}</p>" for _ in range(6))
        docs.append((f"c{c}", "".join(body)))
    manifest = "".join(f'<item id="{n}" href="{n}.xhtml" media-type="application/xhtml+xml"/>' for n, _ in docs)
    manifest += '<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>'
    spine = "".join(f'<itemref idref="{n}"/>' for n, _ in docs)
    nav = "".join(f'<li><a href="{n}.xhtml">{"Оглавление" if n == "contents" else "Глава " + n[1:]}</a></li>' for n, _ in docs)
    opf = ('<package><metadata><dc:title>Ссылки</dc:title><dc:language>ru</dc:language></metadata><manifest>'
           f'{manifest}</manifest><spine>{spine}</spine></package>')
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>')
        z.writestr("OPS/content.opf", opf)
        z.writestr("OPS/nav.xhtml", f'<html><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>')
        for name, body in docs:
            z.writestr(f"OPS/{name}.xhtml", '<?xml version="1.0" encoding="utf-8"?><html xmlns:epub='
                       f'"http://www.idpf.org/2007/ops"><head><title>{name}</title></head><body>{body}</body></html>')
    return out.getvalue()


def links_fb2():
    """An FB2 book with links (G3): a contents section that links to the sections, one far past the
    pages laid out at first, and to a note by a plain link; sections that link back."""
    rng = random.Random(29)
    words = "лорем ипсум долор сит амет consectetur adipiscing elit sed do eiusmod tempor".split()

    def para(n):
        return " ".join(rng.choice(words) for _ in range(n)).capitalize() + "."

    contents = ('<section id="top"><title><p>Оглавление</p></title><p><a l:href="#c2">Глава 2</a></p>'
                '<p><a l:href="#c12">Глава 12</a></p><p><a l:href="#n1">Примечание</a></p></section>')
    sections = "".join(f'<section id="c{c}"><title><p>Глава {c}</p></title><p><a l:href="#top">К оглавлению</a></p>'
                       + "".join(f"<p>{para(rng.randint(40, 90))}</p>" for _ in range(12)) + "</section>" for c in range(1, 13))
    return ('<?xml version="1.0" encoding="utf-8"?>\n<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" '
            'xmlns:l="http://www.w3.org/1999/xlink"><description><title-info><book-title>Ссылки</book-title>'
            f'<lang>ru</lang></title-info></description><body>{contents}{sections}</body>'
            f'<body name="notes"><section id="n1"><title><p>1</p></title><p>{para(20)}</p></section></body></FictionBook>')


def make_links_card(root, settings):
    """A card of two books with links, EPUB and FB2 (G3)."""
    books = os.path.join(root, "books")
    os.makedirs(books, exist_ok=True)
    with open(os.path.join(books, "links.epub"), "wb") as f:
        f.write(links_epub())
    with open(os.path.join(books, "links.fb2"), "w") as f:
        f.write(links_fb2())
    if settings:
        data = os.path.join(root, ".config/paperust")
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "settings.txt"), "w") as f:
            f.write(settings)


def make_card(root, settings):
    os.makedirs(os.path.join(root, "books"), exist_ok=True)
    for name in [
        "reference.epub",
        "images.epub",
        "reference.fb2",
        "scripts.fb2",
        "reference.txt",
        "reference.md",
        "features.md",
    ]:
        shutil.copy(os.path.join(BOOKS, name), os.path.join(root, "books", name))
    para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Лорем ипсум долор.\n\n"
    with open(os.path.join(root, "books", "long.txt"), "w") as f:
        f.write(para * 600)
    with open(os.path.join(root, "books", "long.md"), "w") as f:
        f.write(("# Heading\n" + para + "> quote\nlazy line\n\n```\ncode\n```\n\n- item\n" + para) * 120)
    os.makedirs(os.path.join(root, "books", "sub"), exist_ok=True)
    with open(os.path.join(root, "books", "sub", "short.txt"), "w") as f:
        f.write(para * 5)
    with open(os.path.join(root, "empty.txt"), "w") as f:
        f.write("")
    if settings:
        data = os.path.join(root, ".config/paperust")
        os.makedirs(data, exist_ok=True)
        with open(os.path.join(data, "settings.txt"), "w") as f:
            f.write(settings)


HAND = [
    # home -> library -> open -> pages -> menu -> back
    "down,down,power,down,down,down,up,down-hold,up-hold,power,down,power",
    "down,down,down,power,idle,down,down,down,down,down,down,down,down,down,down,down,down,down",
    # book menu: statistics, go to, settings
    "down,down,power,power,down,down,down,down,power,power,power,down,down,down,power,idle,down,power",
    "down,down,power,power,down,down,power,down,down,power,back,back,back",
    # settings: change font size from the book -> reopen work
    "down,down,power,power,down,down,power,down,power,up,up,up,up,up,up,power,down",
    # settings from home: the reading group (a list of values, a value switched in place), the
    # clock group (the time sync page), the network group (the Wi-Fi networks page), apply
    "up,power,down,down,power,down,power,down,down,down,power,back,down,down,power,down,power,back,back,down,down,power,power,back,back,up,up,up,up,up,power",
    # apps: 2048 and the transfer screens
    "down-hold,down,power,up,left,down,right,back,power,back",
    "down-hold,down,down,power,down,power,back,back,back",
    "down-hold,down,down,down,power,back,down,power,back,down,power,back",
    # sleep and wake
    "down,down,power,power-hold,power-hold,down,power,power-hold,restart,down",
    "down,down,power,wait:700,power-hold,down",
    "wait:700,power-hold,down,power",
    # bookmarks
    "down,down,power,down,down,power,down,down,down,down,down,power,power,down,down,down,down,down,down,power",
    # error: empty file at the card root
    "down,down,down,down,down,down,down,down,down,down,power,back,power,down,power",
    # import / message etc
    "back,back,back,up,back,down,back",
]


def random_script(rng, touch):
    steps = []
    vocab = [
        ("up", 10),
        ("down", 14),
        ("power", 10),
        ("back", 6),
        ("confirm", 2),
        ("left", 2),
        ("right", 2),
        ("up-hold", 3),
        ("down-hold", 3),
        ("power-hold", 1),
        ("up-repeat:3", 2),
        ("down-repeat:4", 2),
        ("idle", 2),
        ("restart", 0.5),
        ("wait:30", 1),
        ("wait:700", 0.3),
        ("unplug", 0.2),
    ]
    if touch:
        vocab += [
            ("tap", 8),
            ("swipe-left", 2),
            ("swipe-right", 2),
            ("swipe-up", 2),
            ("swipe-down", 2),
        ]
    names = [v for v, _ in vocab]
    weights = [w for _, w in vocab]
    for _ in range(rng.randint(15, 60)):
        step = rng.choices(names, weights)[0]
        if step == "tap":
            step = f"tap:{rng.randint(5, 470)}:{rng.randint(5, 470)}"
        steps.append(step)
    return ",".join(steps)


# The firmware of main before the positions (a174f54) that leaves the saved state of a
# migration case (D5).
MAIN_SIM = os.environ.get("GOLDEN_PRE_SIM", os.path.join(REPO, "out", "golden", "sim-a174f54"))
# The simulator under test runs with the FatFs lock rules: a refusal shows on its screens or in
# its stderr, which the trace records.
FATLOCK = os.path.join(REPO, "tools", "fatlock", "run.sh")


def search_keys(text):
    """The presses that type `text` on the keyboard of a search (G4) and confirm it: the rows
    with long presses, the keys of a row with Left and Right, as the cursor of the keyboard moves."""
    rows = ["abcdefghij", "klmnopqrst", "uvwxyz'-.,", "абвгдежзий", "клмнопрсту", "фхцчшщъыьэ",
            "юяёіїєґў!?", "1234567890", ":;\"()&/@#%"]
    row, col, keys = 1, 0, []

    def to(target_row, target_col):
        nonlocal row, col
        while row != target_row:
            keys.append("down-hold" if target_row > row else "up-hold")
            row += 1 if target_row > row else -1
            if row == 0:
                col = 1 if col <= 2 else 4 if col <= 6 else 8
        while col != target_col:
            keys.append("right" if target_col > col else "left")
            if row == 0:
                col = {1: 4, 4: 8, 8: 8}[col] if target_col > col else {8: 4, 4: 1, 1: 1}[col]
            else:
                col += 1 if target_col > col else -1
        keys.append("power")

    for char in text:
        if char == " ":
            to(0, 4)
        else:
            at = next(r for r, keys_row in enumerate(rows) if char in keys_row)
            to(at + 1, rows[at].index(char))
    to(0, 8)
    return ",".join(keys)


def run(sim, board, settings, script, plugged, card="all", pre=None):
    with tempfile.TemporaryDirectory(prefix="golden-") as tmp:
        sd = os.path.join(tmp, "sd")
        out = os.path.join(tmp, "out")
        {"fb2": make_fb2_card, "epub": make_epub_card, "many": make_many_card, "notes": make_notes_card,
         "links": make_links_card}.get(card, make_card)(sd, SETTINGS[settings])
        if pre:
            # The saved state of main's firmware on the card, then the firmware under test.
            subprocess.run([MAIN_SIM, "--board", board, "--sd", sd, "--out", out + "-pre", "--script", pre],
                           capture_output=True, text=True, timeout=600, check=True)
        args = [FATLOCK, sim, "--board", board, "--sd", sd, "--out", out, "--script", script]
        if plugged:
            args += ["--plugged", "1765900000"]
        proc = subprocess.run(args, capture_output=True, text=True, timeout=600)
        lines = []
        for line in proc.stdout.splitlines():
            if line.startswith("frame ") and " -> " in line:
                head, path = line.rsplit(" -> ", 1)
                with open(path, "rb") as f:
                    digest = hashlib.sha1(f.read()).hexdigest()[:16]
                lines.append(f"{head} {digest}")
            else:
                lines.append(line)
        lines.append(f"exit {proc.returncode} {proc.stderr.strip()[:200]}")
        return lines


def main():
    sim, outfile = sys.argv[1], sys.argv[2]
    # Built once here, not by the cases running in parallel.
    subprocess.run([os.path.join(REPO, "tools", "fatlock", "build.sh")], check=True, stdout=subprocess.DEVNULL)
    only = int(sys.argv[4]) if len(sys.argv) > 4 and sys.argv[3] == "--only" else None
    rng = random.Random(20261217)
    cases = []
    for board in BOARDS:
        for settings in SETTINGS:
            for script in HAND:
                cases.append((board, settings, script, False))
    for i in range(240):
        board = rng.choice(BOARDS)
        settings = rng.choice(list(SETTINGS))
        script = random_script(rng, board == "x4pro")
        cases.append((board, settings, script, rng.random() < 0.15))
    # FB2 books only: every hand script on each board in two settings, and random walks.
    fb2_rng = random.Random(20261218)
    for board in BOARDS:
        for settings in ["default", "land"]:
            for script in HAND:
                cases.append((board, settings, script, False, "fb2"))
    for i in range(80):
        board = fb2_rng.choice(BOARDS)
        settings = fb2_rng.choice(list(SETTINGS))
        script = fb2_rng.choice(["down,down,power,", "down,down,power,down,power,", "down,down,power,down,down,power,", "down,down,power,down,down,down,power,", "down,down,power,down,down,down,down,power,", "down,down,power,down,down,down,down,down,power,"]) + random_script(fb2_rng, board == "x4pro")
        cases.append((board, settings, script, fb2_rng.random() < 0.15, "fb2"))
    # EPUB and HTML books only: every hand script on each board in two settings, chapter jumps
    # through the table of contents, and random walks.
    epub_rng = random.Random(20261219)
    jumps = [
        "down,down,power,power,down,down,power,power,down,down,down,power",
        "down,down,power,power,down,down,power,power,down,down,down,down,down,down,power,down,down",
        "down,down,down,power,power,down,down,power,power,down,down,down,down,down,down,down,down,power,down",
        "down,down,down,down,power,power,down,down,power,power,up,power,down,down",
    ]
    for board in BOARDS:
        for settings in ["default", "land"]:
            for script in HAND + jumps:
                cases.append((board, settings, script, False, "epub"))
    for i in range(80):
        board = epub_rng.choice(BOARDS)
        settings = epub_rng.choice(list(SETTINGS))
        opener = epub_rng.choice(["down,down,power,", "down,down,power,down,power,", "down,down,power,down,down,power,", "down,down,power,down,down,down,power,"])
        script = opener + epub_rng.choice(["", "power,down,down,power,power,down,down,down,"]) + random_script(epub_rng, board == "x4pro")
        cases.append((board, settings, script, epub_rng.random() < 0.15, "epub"))
    # D5: the font or the margins change in the middle of a book, a bookmark is used after a font
    # change, and the saved state of main's firmware is opened by the firmware under test. The
    # book menu opens on the row of the current chapter (`row`: on page 5, without bookmarks;
    # one more with a bookmark), or on the first row in a book without chapters.
    books = [
        ("all", "down,down,down,down,down,power", 0),  # long.txt
        ("all", "down,down,down,down,down,down,down,down,power", 6),  # reference.md
        ("all", "down,down,down,down,down,down,down,power", 6),  # reference.fb2
        ("all", "down,down,down,down,down,down,power", 6),  # reference.epub
        ("fb2", "down,down,down,down,power", 7),  # long.fb2
        ("epub", "down,down,power", 6),  # long.epub
    ]

    def to_row(cursor, row):
        """The presses that move the cursor of the book menu from `cursor` to `row`."""
        return ["down"] * (row - cursor) if row > cursor else ["up"] * (cursor - row)

    def menu(cursor, row):
        return ",".join(["power", *to_row(cursor, row), "power"])

    # In the settings of a book, on "Font size" of the reading group: its list, the next size,
    # then "Apply" on the first row; "Page margins" is the fourth row. `font_flat` is the same
    # on the single list of the firmware before the groups, which leaves the saved state (pre=).
    font = "power,down,power,up,power"
    font_flat = "power,up,power"
    margins = "down,down,down,power,down,power,up,up,up,up,power"
    for board in ["x4", "x3"]:
        for settings in ["default", "land"]:
            for card, opener, row in books:
                pages = opener + ",down,down,down,down"
                marked = row + 1 if row else 0
                cases.append((board, settings, f"{pages},{menu(row, 2)},{font},down,down,restart,down", False, card))
                cases.append((board, settings, f"{pages},{menu(row, 2)},{margins},down,restart,down", False, card))
                mark = f"{menu(row, 5)},{menu(marked, 2)},{font},{menu(marked, 6)},down"
                cases.append((board, settings, f"{pages},{mark}", False, card))
    for board in ["x4", "x3"]:
        for card, opener, row in books:
            pages = opener + ",down,down,down,down"
            marked = row + 1 if row else 0
            for pre in [f"{pages},{menu(row, 5)},down,down", f"{pages},{menu(row, 5)},down,{menu(marked, 2)},{font_flat},down"]:
                cases.append((board, "default", f"down,up,{menu(marked, 6)},down,restart,down", False, card, pre))
    # Page cache v2: a book of many chapters, restarted in the middle of its layout (no idle
    # time), then read on past where the layout stopped, with the chapter list at the end; and a
    # font change far into the book, then a restart.
    many = "down,down,down,power"
    for board in BOARDS:
        for settings in ["default", "land"]:
            cases.append((board, settings, f"{many},{','.join(['down'] * 12)},restart,{','.join(['down'] * 25)},power", False, "many"))
            cases.append((board, settings, f"{many},down,down,restart,down,restart,{','.join(['down'] * 6)},power,down,down,down", False, "many"))
            jump = f"{many},idle,power,{','.join(['down'] * 20)},power"
            cases.append((board, settings, f"{jump},power,{','.join(['up'] * 24)},power,{font},down,down,restart,down,power", False, "many"))
            cases.append((board, settings, f"{jump},power,{','.join(['up'] * 24)},power,{margins},down,restart,down", False, "many"))
    # D8: the time synced from the settings of an open book over the open network, the radio on;
    # on X3 and X4 the book is closed meanwhile and opens again on its page. Left with Back, by
    # sleep (on battery, or the clock on external power) and a wake, or by a restart. A book
    # without chapters (long.txt), so that its menu opens on its first row.
    # The settings open on the reading group: its last row "All settings" (Up twice from the
    # first setting), the clock group, "Sync time"; Back goes to the groups, then out.
    sync = ",".join(["down"] * 5 + ["power", "down", "down", "down", "power", "down", "down", "power"]
                    + ["up", "up", "power", "down", "down", "power", "down", "power"]
                    + ["power", "down", "power"])
    for board in BOARDS:
        for settings in SETTINGS:
            cases.append((board, settings, f"{sync},back,back,back,back,down", False))
        cases.append((board, "default", f"{sync},power-hold,power-hold,back,back,back,down", False))
        cases.append((board, "default", f"{sync},power-hold,power-hold,back,back,back,down", True))
        cases.append((board, "default", f"{sync},restart,down", False))
    # Settings in groups: the time zone in the list of a region (X3 and X4: Confirm, Right pages,
    # Left steps the zone on its row; X4 Pro: Power, holding Down pages), Back cancels a list,
    # the theme switched in place, the level of the light set by taps on the X4 Pro (a segment,
    # Done, then a tap outside that cancels), and a size changed in the reading group opened
    # from a book (long.txt), then "All settings" and Back, which lays the book out again.
    zone_keys = "up,down,down,confirm,confirm,back,up,up,up,up,up,up,confirm,right,down,confirm,left,back,back,down"
    zone_pro = "up,down,down,power,power,back,up,up,up,up,up,up,power,down-hold,down,power,back,back,down"
    for settings in ["default", "dark"]:
        for board in ["x4", "x3"]:
            cases.append((board, settings, zone_keys, False))
        cases.append(("x4pro", settings, zone_pro, False))
        cases.append(("x4pro", settings, "up,tap:240:141,tap:240:211,tap:303:405,tap:240:483,tap:240:211,tap:440:405,tap:2:2,back,back,down", False))
        for board in BOARDS:
            cases.append((board, settings, "up,power,power,down,back,back,back,down", False))
            cases.append((board, settings, "up,down,power,power,back,back,down", False))
            book = "down,down,down,down,down,power,down,down,power,down,down,power"
            cases.append((board, settings, f"{book},power,down,down,power,up,up,power,back,idle,down", False))
    # G1, notes: from the book menu ("Notes on this page", above the row of the current chapter
    # the menu opens on) on every board, the popup of a page's one note (Down stays on its last
    # page, Power closes it) and the list of a page with two; the place stays, across a restart
    # too. On the X4 Pro a tap on a reference opens its note, a tap on the sheet turns a long
    # note's pages, a swipe goes back, a tap above the sheet or Back closes it. A place that
    # main's firmware saved opens on its page.
    for board in BOARDS:
        for settings in ["default", "dark"]:
            cases.append((board, settings, "power,power,power,up,power,down,power,down,down,back,back,down", False, "notes"))
            cases.append((board, settings, "power,power,down,down,power,up,power,down,power,back,restart,down", False, "notes"))
            cases.append((board, settings, "power,down,power,power,up,power,back,down,power,up,power,power", False, "notes"))
        cases.append((board, "default", "down,power,up,power,back,back,down", False, "notes", "power,power,down,down,down"))
    for settings in ["default", "dark"]:
        cases.append(("x4pro", settings, "power,down,power,tap:72:587,tap:240:100,down,tap:410:416,tap:240:600,swipe-right,back,down", False, "notes"))
        cases.append(("x4pro", settings, "power,down,power,down,tap:410:416," + ",".join(["tap:240:600"] * 8) + ",down", False, "notes"))
    # G3, links: from the book menu ("Links on this page", above the first chapter row; "Return"
    # above it once a link was followed) on every board: a link to a chapter laid out and back, a
    # link out of the book and one to nothing (their notices), a link far past the pages laid out
    # (long work, with a message first on the C3) and back, an FB2 link to a note; the place a
    # link leads to stays across a restart, its way back does not. On the X4 Pro a tap follows a
    # link and Back returns. The menu opens on the row of the current chapter: `ups` from there
    # to "Return".
    def ups(n):
        return ",".join(["up"] * n)

    for board in BOARDS:
        for settings in ["default", "dark"]:
            cases.append((board, settings, f"power,power,power,up,power,power,power,{ups(3)},power,down,power,up,power,"
                          "down,down,power,back,down,power,back,back,back,down", False, "links"))
            cases.append((board, settings, f"power,power,power,up,power,down,power,power,{ups(11)},power,down", False, "links"))
            cases.append((board, settings, f"power,down,power,power,up,power,down,power,power,{ups(14)},power,power,up,power,"
                          "down,down,power,back,down", False, "links"))
        cases.append((board, "default", "power,power,power,up,power,power,restart,down,power,back", False, "links"))
    for settings in ["default", "dark"]:
        cases.append(("x4pro", settings, "power,power,tap:60:80,back,tap:120:122,back,tap:100:163,tap:240:400,tap:60:206,"
                      "back,back,back", False, "links"))
    # G4, search: from the book menu ("Search in the book", after "Add bookmark"; two rows lower
    # on the X4 Pro, after the light) on every board, a query typed with the buttons on the
    # keyboard of the search, the results, a match shown with its words underlined, "Next match"
    # and "Previous match", a page turn that takes the underline away, "Return" to the page the
    # search left and a restart. In long.txt (no chapters: the menu opens on its first row) the
    # matches pass the cap (100 on the C3, 500 on the X4 Pro): "Next matches" goes on, and a match
    # of the second hundred is laid out to on the C3. In reference.epub the menu opens on its
    # first chapter, the row after the head.
    for board in BOARDS:
        head = 9 if board == "x4pro" else 7
        search = head - 1
        for settings in ["default", "dark"]:
            # long.txt: results, a match, next, previous, a turn, Return, a restart.
            txt = "down,down,down,down,down,power,down,down"
            cases.append((board, settings, f"{txt},{menu(0, search)},{search_keys('amet')},power,"
                          f"{menu(0, head + 1)},{menu(0, head + 2)},down,up,{menu(0, head + 2)},restart,down", False))
            # The next matches past the cap, a match of them, back to the results and Return.
            cases.append((board, settings, f"{txt},{menu(0, search)},{search_keys('ipsum')},up,up,power,power,"
                          f"{menu(0, head)},back,{menu(0, head + 2)},back", False))
        # reference.epub, whose first match is in its second chapter, on whose row the menu opens
        # after the rows of the search: the recent query again and its second match ("ежиум"
        # finds "ёжиум"); a query of Cyrillic and Latin words found nowhere, Back from its results
        # to the menu, which has the rows of the search now.
        epub = "down,down,down,down,down,down,power,down"
        cases.append((board, "default", f"{epub},{menu(head, search)},{search_keys('ежиум')},power,"
                      f"{menu(head + 4, search)},power,down,power,back,back,back", False))
        cases.append((board, "land", f"{epub},{menu(head, search)},{search_keys('ёж and')},back,back,back,down", False))
    if only is not None:
        cases = cases[:only]
    with open(outfile, "w") as f:
        for n, (board, settings, script, plugged, *rest) in enumerate(cases):
            card = rest[0] if rest else "all"
            pre = rest[1] if len(rest) > 1 else None
            label = "" if card == "all" else f" card={card}"
            if pre:
                label += f" pre={pre}"
            f.write(f"## case {n} {board} {settings} plugged={plugged}{label} {script}\n")
            for line in run(sim, board, settings, script, plugged, card, pre):
                f.write(line + "\n")
            f.flush()


if __name__ == "__main__":
    main()
