# Xteink manufacturer documentation (reference copies)

Official user documentation for the Xteink X4 Pro, X4, X4 Classic (X4 V2) and X3, downloaded
unchanged from Xteink sites. All files were retrieved on **2026-12-15**. These are third-party
copyrighted materials, kept here only as reference for Paperust UI and hardware work.

How the extracts were made:

- `*.txt` next to a PDF: the PDF's own text layer (pypdf). The text order follows the PDF
  layout, so diagram labels can appear out of order. Some PDFs also contain hidden text left
  from older drafts (see the note on the X4 Pro guide).
- `*.ocr.txt`: OCR (macOS Vision), used where the PDF is only images. The English pages are
  reliable. CJK pages are poor; use the PDF for those.
- `page_pNN.png`: page NN of the PDF rendered to an image (device overview diagrams and key
  screens).
- `*.md` next to an HTML file: the page's `<main>` content as plain markdown. Customer reviews
  and the comment form are cut from the product and blog extracts; the HTML is complete.

Model codes used by Xteink's own backend (`firmware-page/api/tutorial-categories.json`):
X4 Pro = `ESP32S3_X4_TL`, X4 Classic = `ESP32S3_X4_CLA`, X3 = `ESP32C3_X3`, X4 = `ESP32C3`.
In Japanese and Traditional Chinese file names the X4 is called `A1`.

## User guides and quick start guides (PDF)

The "User Guides Center" page links one PDF per model. The EU store and the global store link
different versions for X3 and X4 Classic; both are kept.

| Folder / file | Model | Title | URL | Size | Pages |
|---|---|---|---|---|---|
| `x4pro-quick-start-guide/X4_Pro_User_Guide_0818.pdf` | X4 Pro | XTEINK X4 Pro Quick Start Guide (EN, TC, ES, FR, IT, DE, JP, PT) | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/X4_Pro_User_Guide_0818.pdf (same file on the EU CDN: `…/0690/5452/9634/files/X4_Pro_User_Guide_0818.pdf`) | 17,998,472 B | 76 |
| `x4pro-quick-start-guide/X4_Pro_User_Guide_0818.txt` | X4 Pro | text layer | — | 65,243 B | — |
| `x4pro-quick-start-guide/page_p03.png`, `page_p05.png`, `page_p06.png` | X4 Pro | Device overview; First use (charging, Settings); network and update | — | — | — |
| `x4-user-guide/X4_User_Guide.pdf` | X4 (original, ESP32-C3) | XTEINK X4 Ultra-thin Magnetic Back E-Reader User Guide (EN) | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/X4_User_Guide.pdf (same file on the EU CDN) | 1,119,806 B | 10 |
| `x4-user-guide/X4_User_Guide.txt` | X4 | text layer | — | 7,820 B | — |
| `x4-user-guide/page_p03.png`, `page_p04.png`, `page_p10.png` | X4 | Device overview; Home screen and specifications; Settings ("Others") | — | — | — |
| `x4-user-guide-ja/A1-JP-online_Manual.pdf` | X4 | XTEINK X4 取扱説明書 (JA) | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/A1-JP-online_Manual.pdf | 521,512 B | 10 |
| `x4-user-guide-ja/A1-JP-online_Manual.txt`, `page_p03.png` | X4 | text layer; device overview | — | 11,453 B | — |
| `x4-user-guide-zh-hant/A1-TCN-Online_Manual.pdf` | X4 | XTEINK X4 user guide (Traditional Chinese) | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/A1-_TCN_-Online_Manual.pdf | 557,089 B | 10 |
| `x4-user-guide-zh-hant/A1-TCN-Online_Manual.txt` | X4 | text layer | — | 7,769 B | — |
| `x3-user-guide-eng/X3-ENG-User-Guide.pdf` | X3 | XTEINK X3 Ultra Compact Magnetic E-Reader User Guide (EN, full manual) — linked from the EU store | https://cdn.shopify.com/s/files/1/0690/5452/9634/files/X3-ENG-User-Guide.pdf | 601,173 B | 19 |
| `x3-user-guide-eng/X3-ENG-User-Guide.txt` | X3 | text layer | — | 19,056 B | — |
| `x3-user-guide-eng/page_p03.png`, `page_p05.png`, `page_p16.png`, `page_p17.png` | X3 | Device overview; power and Home screen (with on-screen button hints); button customization | — | — | — |
| `x3-quick-start-guide-0914/X3_User_Guide_0914.pdf` | X3 | XTEINK X3 Quick Start Guide (EN, TC, ES, FR, IT, DE, JP; image-only) — linked from the global store | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/X3_User_Guide_0914.pdf | 10,698,796 B | 84 |
| `x3-quick-start-guide-0914/X3_User_Guide_0914.ocr.txt` | X3 | OCR | — | 51,176 B | — |
| `x3-quick-start-guide-0914/page_p03.png`, `page_p05.png`, `page_p06.png` | X3 | Device overview; First use (button icons under the screen); network and update | — | — | — |
| `x4-classic-user-guide-0715/X4_Classic_User_Guide_0715.pdf` | X4 Classic (X4 V2) | XTEINK X4 Classic Pocket-Sized Magnetic E-Reader User Manual (EN; image-only) — linked from the EU store | https://cdn.shopify.com/s/files/1/0690/5452/9634/files/X4_Classic_User_Guide_0715.pdf | 8,463,445 B | 18 |
| `x4-classic-user-guide-0715/X4_Classic_User_Guide_0715.ocr.txt`, `page_p04.png`, `page_p06.png`, `page_p14.png` | X4 Classic | OCR; device overview; reading features; settings | — | 13,513 B | — |
| `x4-classic-quick-start-guide-0914/X4_Classic_User_Guide_0914.pdf` | X4 Classic | XTEINK X4 Classic Quick Start Guide (EN, ES, FR, IT, DE, JP; image-only) — linked from the global store | https://cdn.shopify.com/s/files/1/0759/9344/8689/files/X4_Classic_User_Guide_0914.pdf | 10,404,332 B | 76 |
| `x4-classic-quick-start-guide-0914/X4_Classic_User_Guide_0914.ocr.txt`, `page_p03.png`, `page_p05.png`, `page_p06.png` | X4 Classic | OCR; device overview; First use; network and update | — | 52,253 B | — |

## Web pages

| Folder / file | Model | Title | URL | Size |
|---|---|---|---|---|
| `user-guide-center/www-user-guide.html`, `.md` | all | XTEINK User Guides Center (global store) | https://www.xteink.com/pages/user-guide | 619,209 B / 905 B |
| `user-guide-center/eu-user-guide.html`, `.md` | all | XTEINK User Guides Center (EU store; the page cited in `docs/NAVIGATION.md`) | https://eu.xteink.com/pages/user-guide | 555,952 B / 1,042 B |
| `product-x4pro/xteink-x4-pro-pocket-ereader.html`, `.md` | X4 Pro | Product page: specs, box contents, FAQs | https://www.xteink.com/products/xteink-x4-pro-pocket-ereader | 1,370,681 B / 11,580 B |
| `product-x3/xteink-x3.html`, `.md` | X3 | Product page: specs, box contents, FAQs | https://www.xteink.com/products/xteink-x3 | 1,295,207 B / 8,354 B |
| `product-x4-classic/xteink-x4-classic-pocket-ereader.html`, `.md` | X4 Classic | Product page: specs, box contents, FAQs | https://www.xteink.com/products/xteink-x4-classic-pocket-ereader | 1,220,735 B / 9,204 B |
| `blog-x4pro-faq/www-x4-pro-faq-specs-support.html`, `.md` | X4 Pro | XTEINK X4 Pro FAQ: Formats, Storage, Charging, Front Light, and Support (dated July 23, 2026 on www, October 26, 2026 on eu; same text) | https://www.xteink.com/blogs/product/x4-pro-faq-specs-support | 609,674 B / 9,270 B |
| `blog-x4pro-vs-x4-vs-x3/www-xteink-x4-pro-vs-x4-vs-x3.html`, `.md` | X4 Pro, X4, X3 | XTEINK X4 Pro vs X4 vs X3 (dated July 28, 2026 on www, October 26, 2026 on eu; same text) | https://www.xteink.com/blogs/product/xteink-x4-pro-vs-x4-vs-x3 | 604,357 B / 7,590 B |
| `firmware-page/www-firmware.html`, `.md` | all | Firmware (Shopify shell; the content is an iframe of `https://xtcloud.xteink.com/firmware?embed=1&surface=shopify&theme=light&lang=en`) | https://www.xteink.com/pages/firmware | 605,414 B / 144 B |
| `firmware-page/web-flasher-strings-en.md` | all | English UI strings of the web (WebSerial) firmware flasher, extracted from its locale bundle | https://xtcloud.xteink.com/assets/en-CVnr_GhL.js | 12,841 B |
| `firmware-page/release-notes.md` | all | Official firmware release notes, all four models, converted from the JSON below | see next row | 39,273 B |
| `firmware-page/api/release-notes-<model_code>.json` | per model | Release-note timeline (public API behind the firmware page) | https://api-prod.xteink.com/api/v2/public/firmware-announcements/timeline?model_code=<model_code>&page_size=20&lang=en | 856–26,366 B |
| `firmware-page/api/tutorial-categories.json`, `tutorial-list_<id>.json` | per model | Tutorial catalogue: model codes and links to the video "User Guide" for each model (videos not downloaded) | https://api-prod.xteink.com/api/v2/public/tutorial/categories, `…/tutorial/list?category_id=<id>` | 339–7,537 B |

## Found but not saved

- Video tutorials ("X4 Pro - User Guide", "X3 - User Guide", "X4 - User Guide", "X4 Classic -
  User Guide", "X4 Pro - Unboxing Instructions") — links in `firmware-page/api/tutorial-list_*.json`.
- https://www.xteink.com/pages/support redirects to the Contact page; it has no documents.
- https://www.xteink.cn (mainland China) is a single-page app on the same backend
  (`api-prod.xteink.cn`); it lists the same four models and has no separate PDF manuals.
- The "digital user manual" that the quick start guides open via QR code is inside the XTEINK
  phone app; it is not published on the web.
- `compare-our-products` and `xteink-apps` pages: no device documentation (the comparison
  table is rendered by script and repeated on each product page).
