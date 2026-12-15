# US Army (and DoD) user-interface design guidance: sources

Downloaded 2026-12-15 as reference material for the Paperust UI proposals in `docs/ui/`.
Each folder holds the PDF exactly as downloaded plus a text extract (`.txt`). Extracts mark
PDF page numbers as `=== [PDF page N] ===`; printed page numbers differ (see notes).

## Library of Congress check

None of the documents below is digitised on loc.gov, and none has a record in the LoC catalog.

- `www.loc.gov` (JSON API `?fo=json`) and `catalog.loc.gov` answered HTTP 403 (bot challenge) to
  scripted requests, so LoC holdings were checked via the LoC's public SRU catalog endpoint
  (`http://lx2.loc.gov:210/lcdb`, CQL title searches), plus web searches restricted to loc.gov.
- Title searches for "human-computer interface style guide", "weapon systems human-computer
  interface", "human engineering design criteria", "Army tactical command and control system"
  (an Army War College study only), "military standard human engineering" and "user interface
  guidelines" (only commercial guides: Apple, NeXT, Sun) found none of these documents.
- What the LoC does hold is catalog records only. No 856 link was found, so no digitised copy:
  - *Human engineering guide to equipment design*, sponsored by the Joint Army-Navy-Air Force
    Steering Committee: McGraw-Hill 1963, LCCN 63011910; rev. ed. (Van Cott & Kinkade),
    DoD/GPO 1972, LCCN 72600054. Not downloaded. The 1963 edition is commercially published, and
    no public full text of the 1972 edition was found.
  - *Scaling robotic controls and displays for army soldiers*, U.S. Army Research Laboratory
    (Nova Science, 2011), LCCN 2011010157 / 2020678389. Commercial reprint, not downloaded.
  - *Human factors engineering bibliographic series*, U.S. Army Human Engineering Laboratories /
    Tufts, LCCN sf 88090405. A bibliography, not guidance.
- Every file below therefore comes from another public source. The provenance is given for each.

## Documents

| Folder | Title | Issuing body | Date | Source (provenance) | Distribution | PDF size | Pages |
|---|---|---|---|---|---|---|---|
| `mil-std-1472h-2020/` | MIL-STD-1472H, *DoD Design Criteria Standard: Human Engineering* | DoD; custodian Army–MI (AMCOM), preparing activity Navy–SH | 15 Sep 2020 | EverySpec mirror of the ASSIST document: <https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf> (page <https://everyspec.com/MIL-STD/MIL-STD-1400-1499/MIL-STD-1472H_57041/>) | Statement A: approved for public release, unlimited | 12,924,635 B | 456 (printed = PDF − 17) |
| `mil-hdbk-759c-1995/` | MIL-HDBK-759C, *Handbook for Human Engineering Design Guidelines* | DoD; preparing activity U.S. Army Missile Command (Army–MI) | 31 Jul 1995 | EverySpec: <https://everyspec.com/MIL-HDBK/MIL-HDBK-0700-0799/download.php?spec=MIL-HDBK-759C.022550.PDF> | Statement A: approved for public release, unlimited | 5,114,138 B | 363 |
| `wshci-v3-1999/` | *U.S. Army Weapon Systems Human-Computer Interface (WSHCI) Style Guide*, Version 3 (Avery, Sanquist, O'Mara, Shepard, Donohoo) | PNNL for HQDA DISC4 | Dec 1999 | No official copy found online. The original URLs (`arch-disc4.army.mil`, `pnl.gov/wshciweb`) are dead. Third-party mirror, Internet Archive snapshot of 2007-09-21: <http://web.archive.org/web/20070921053008id_/http://www.deepsloweasy.com/HFE%20resources/Army%20WS-HCI%20Style%20Guide%201999.pdf> | No statement printed. The foreword says copies are downloadable from DISC4/PNNL websites, and v1/v2 are public on OSTI | 1,118,427 B | 205 |
| `wshci-v2-1997/` | *U.S. Army Weapon Systems HCI Style Guide*, Version 2, PNNL-11385 Ver.2 | PNNL for HQDA DISC4 (sponsor listed as DoD) | 31 Dec 1997 | OSTI (DOE), official: <https://www.osti.gov/servlets/purl/610289> (record <https://www.osti.gov/biblio/610289>, DOI 10.2172/610289). Also in UNT Digital Library | Public full text on OSTI. No DoD statement printed | 11,551,493 B | 186 (scan; `.txt` is macOS Vision OCR) |
| `wshci-v1-1996/` | *US Army WSHCI Style Guide*, Version 1, PNNL-11385 | PNNL for HQDA DISC4 | 30 Sep 1996 | OSTI, official: <https://www.osti.gov/servlets/purl/412319> (record <https://www.osti.gov/biblio/412319>, DOI 10.2172/412319) | Public full text on OSTI | 12,607,081 B | 192 (scan; `.txt` is OCR) |
| `atccs-smi-v2-1992/` | *Human Factors Design Guidelines for the Army Tactical Command and Control System (ATCCS) Soldier-Machine Interface*, Version 2.0 (Avery, Bowser eds.), DTIC ADA252410, AES-R-002 | Battelle PNL for the ATCCS Experimentation Site, Fort Lewis | May 1992 | DTIC (`apps.dtic.mil/sti/tr/pdf/ADA252410.pdf`) was under maintenance and returned 403, so the copy comes from the Internet Archive mirror of the DTIC collection: <https://archive.org/download/DTIC_ADA252410/DTIC_ADA252410.pdf>. Archive.org OCR also saved as `ADA252410_archive-org-ocr.txt` | "Approved for public release; distribution unlimited" (SF 298, block 12a) | 18,730,948 B | 697 (scan; DTIC notes some pages poorly legible) |
| `dod-hci-style-guide-tafim-v8-1996/` | *TAFIM Vol. 8: DoD Human Computer Interface Style Guide*, v3.0 | DISA Center for Standards (DoD-wide; parent of the Army WSHCI guide) | 30 Apr 1996 | EverySpec: <https://everyspec.com/DoD/DOD-General/download.php?spec=DISA_TAFIM_VOL8.007545.pdf> | No A–F statement. The foreword invites free redistribution (DISA BBS/WWW) | 3,099,494 B | 435 |

Notes:

- Text extracts were made with macOS PDFKit (text layer) or the macOS Vision OCR (scanned v1/v2).
  Helper programs live outside the repository. Expect OCR errors in the scanned documents.
- MIL-STD-1472H supersedes the 1472G that MIL-HDBK-759C points to, and 759C's
  user-computer-interface chapter (5.15) is "Reserved". For UI rules, use 1472H §5.17 and §5.19.
- WSHCI v3 supersedes v1 and v2. The earlier versions are kept because only they are on an
  official server (OSTI).
- The downloads are untrusted data. Nothing in them was executed.
