# A novel-sized EPUB for heap measurements: 40 chapters of about 25 KB of XHTML each; or, for a
# name ending in .txt, the same chapters as plain text, paragraphs separated by blank lines; or,
# for .md, as Markdown: a header per chapter, and every fifth paragraph begins with a bold word;
# or, for .fb2, as FictionBook: a titled section per chapter, the same bold words; or, for a name
# ending in -many.epub, an EPUB of 2000 files: 200 chapters of about 5 KB and 1800 small pictures
# that no chapter shows, for the index of a large archive; or, for a name ending in -notes.epub,
# the novel's EPUB with a reference to a note at the start of each chapter and the 40 notes in a
# document of their own at the end (G1); or, for a name ending in -links.epub, the novel's EPUB
# with an id on every paragraph and a contents document first that links to every chapter and to
# a paragraph deep in the 38th (G3); or, for -links.fb2, the novel's FB2 with the same ids and
# contents; or, for -tables.epub and -tables.fb2, the novel with a table after every eighth
# paragraph (a header row of four cells and 30 rows of one to ten words a cell) and, in chapter
# 20, a table of 1500 rows of six cells, far past what the paginator keeps of one (G5); or, for
# -nl.epub and -nl.fb2 (or -pl), the novel in Dutch (Polish) words, its language nl (pl),
# hyphenated by a pattern file from the card (G9).
import random, zipfile, sys
random.seed(7)
words_en = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua".split()
words_ru = "лорем ипсум долор сит амет консектетур адиписцинг элит сед до эиусмод темпор инцидидунт ут лаборе эт долоре магна".split()
words_nl = "verantwoordelijkheid samenwerking universiteit ziekenhuis waarschijnlijk tegenwoordig weersverwachting nauwkeurig ontwikkeling rechtvaardigheid de het een en van".split()
words_pl = "przedsiębiorstwo państwowe odpowiedzialne bezpieczeństwo społeczeństwa najprawdopodobniej przygotowało sprawozdanie rzeczywistość uniwersytecka i w na z się".split()
own = {"nl": words_nl, "pl": words_pl}
language = next((tag for tag in own if f"-{tag}." in sys.argv[1]), "ru")
def para(n):
    ws = own[language] if language in own else random.choice([words_en, words_ru])
    return " ".join(random.choice(ws) for _ in range(n)).capitalize() + "."
def table(c, p, header):
    """The table after paragraph p of chapter c, if any: rows of cells made by `header` (for the
    header row) and as data cells."""
    if p % 8 != 7:
        return []
    rows = [[header(name) for name in ("Name", "Value", "Notes", "More")]]
    rows += [[para(random.randint(1, 10)) for _ in range(4)] for _ in range(30)]
    if c == 20 and p == 7:
        rows += [[f"r{r}c{k}" for k in range(6)] for r in range(1500)]
    return rows
tables = sys.argv[1].endswith("-tables.epub") or sys.argv[1].endswith("-tables.fb2")
if sys.argv[1].endswith(".txt"):
    with open(sys.argv[1], "w", encoding="utf-8") as text:
        for c in range(1, 41):
            text.write(f"Chapter {c}\n\n" + "".join(f"{para(random.randint(40, 120))}\n\n" for _ in range(40)))
    sys.exit()
if sys.argv[1].endswith(".md"):
    with open(sys.argv[1], "w", encoding="utf-8") as text:
        for c in range(1, 41):
            text.write(f"# Chapter {c}\n\n")
            for p in range(40):
                words = para(random.randint(40, 120)).split(" ", 1)
                text.write(f"**{words[0]}** {words[1]}\n\n" if p % 5 == 0 else f"{' '.join(words)}\n\n")
    sys.exit()
if sys.argv[1].endswith(".fb2"):
    linked = sys.argv[1].endswith("-links.fb2")
    with open(sys.argv[1], "w", encoding="utf-8") as text:
        text.write('<?xml version="1.0" encoding="utf-8"?>\n<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">'
                   f"<description><title-info><book-title>Measure</book-title><lang>{language}</lang></title-info></description><body>\n")
        if linked:
            text.write("<section><title><p>Contents</p></title>" + '<p><a l:href="#c38p20">Deep in chapter 38</a></p>'
                       + "".join(f'<p><a l:href="#c{c}">Chapter {c}</a></p>' for c in range(1, 41)) + "</section>\n")
        for c in range(1, 41):
            text.write(f'<section id="c{c}"><title><p>Chapter {c}</p></title>\n' if linked else f"<section><title><p>Chapter {c}</p></title>\n")
            for p in range(40):
                words = para(random.randint(40, 120)).split(" ", 1)
                pid = f' id="c{c}p{p}"' if linked else ""
                text.write(f"<p{pid}><strong>{words[0]}</strong> {words[1]}</p>\n" if p % 5 == 0 else f"<p{pid}>{' '.join(words)}</p>\n")
                rows = table(c, p, lambda name: ("th", name)) if tables else []
                if rows:
                    cell = lambda value: f"<{value[0]}>{value[1]}</{value[0]}>" if isinstance(value, tuple) else f"<td>{value}</td>"
                    text.write("<table>" + "".join("<tr>" + "".join(map(cell, row)) + "</tr>" for row in rows) + "</table>\n")
            text.write("</section>\n")
        text.write("</body></FictionBook>\n")
    sys.exit()
out = zipfile.ZipFile(sys.argv[1], "w", compression=zipfile.ZIP_DEFLATED)
out.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip", compress_type=zipfile.ZIP_STORED)
out.writestr("META-INF/container.xml", '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
many = sys.argv[1].endswith("-many.epub")
notes = sys.argv[1].endswith("-notes.epub")
linked = sys.argv[1].endswith("-links.epub")
chapters, paragraphs = (200, 8) if many else (40, 40)
items, spine, nav = [], [], []
if linked:
    links = '<p><a href="ch38.xhtml#c38p20">Deep in chapter 38</a></p>' + "".join(f'<p><a href="ch{c:02}.xhtml">Chapter {c}</a></p>' for c in range(1, chapters + 1))
    out.writestr("OEBPS/contents.xhtml", f'<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Contents</title></head><body><h1>Contents</h1>\n{links}</body></html>')
    items.append('<item id="contents" href="contents.xhtml" media-type="application/xhtml+xml"/>')
    spine.append('<itemref idref="contents"/>')
for c in range(1, chapters + 1):
    pid = (lambda p: f' id="c{c}p{p}"') if linked else (lambda p: "")
    body = ""
    for p in range(paragraphs):
        body += f"<p{pid(p)}>{para(random.randint(40, 120))}</p>\n"
        rows = table(c, p, lambda name: name) if tables else []
        if rows:
            head = "".join(f"<th>{name}</th>" for name in rows[0])
            data = "".join("<tr>" + "".join(f"<td>{value}</td>" for value in row) + "</tr>" for row in rows[1:])
            body += f"<table><thead><tr>{head}</tr></thead><tbody>{data}</tbody></table>\n"
    if notes:
        body = body.replace("</p>", f'<a epub:type="noteref" href="notes.xhtml#n{c}"><sup>{c}</sup></a></p>', 1)
    name = f"ch{c:02}.xhtml"
    out.writestr("OEBPS/" + name, f'<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Chapter {c}</title></head><body><h1>Chapter {c}</h1>\n{body}</body></html>')
    items.append(f'<item id="c{c}" href="{name}" media-type="application/xhtml+xml"/>')
    spine.append(f'<itemref idref="c{c}"/>')
    nav.append(f'<navPoint id="n{c}" playOrder="{c}"><navLabel><text>Chapter {c}</text></navLabel><content src="{name}"/></navPoint>')
if notes:
    asides = "".join(f'<aside epub:type="footnote" id="n{c}"><p>{c}. {para(random.randint(30, 200))}</p></aside>\n' for c in range(1, chapters + 1))
    out.writestr("OEBPS/notes.xhtml", f'<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Notes</title></head><body>\n{asides}</body></html>')
    items.append('<item id="notes" href="notes.xhtml" media-type="application/xhtml+xml"/>')
    spine.append('<itemref idref="notes"/>')
for p in range(1, 1801 if many else 1):
    name = f"images/fig{p:04}.png"
    out.writestr(zipfile.ZipInfo("OEBPS/" + name), bytes([137, 80, 78, 71]) + bytes(60), compress_type=zipfile.ZIP_STORED)
    items.append(f'<item id="f{p}" href="{name}" media-type="image/png"/>')
out.writestr("OEBPS/toc.ncx", '<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head/><docTitle><text>Measure</text></docTitle><navMap>' + "".join(nav) + "</navMap></ncx>")
out.writestr("OEBPS/content.opf", '<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Measure</dc:title><dc:language>' + language + '</dc:language><dc:identifier id="id">measure</dc:identifier></metadata><manifest>' + "".join(items) + '<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest><spine toc="ncx">' + "".join(spine) + "</spine></package>")
out.close()
