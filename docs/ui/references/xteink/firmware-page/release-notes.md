# Xteink official firmware release notes

Source: https://api-prod.xteink.com/api/v2/public/firmware-announcements/timeline?model_code=<code>&page_size=20&lang=en (backend of https://www.xteink.com/pages/firmware). Retrieved 2026-12-15. Converted from JSON; text unchanged apart from HTML tag removal.

## XTEINK X4Pro (`ESP32S3_X4_TL`)


### 26121201 — released 2026-12-12

**26121202**

[Reading]1. Added excerpt comments: view and edit note cards on the excerpt details page with persistent icons and Cloud Sync support
2. Added Japanese mixed-script and conjugated-word dictionary lookup, with character-by-character selection fine-tuning in the lookup popup
3. Improved dictionary index caching, multi-dictionary fallback, and key-based word selection responsiveness
4. Fixed TTF underline rendering at tight line spacing, text overflow in English reading panels, and inconsistent layout orientation handling
5. Fixed XTC reading menu progress display and long-press page-turning issues
[Settings & System]
1. Fixed an issue with taking screenshots in landscape mode
2. Fixed overlapping borders/buttons in Control Center previews, shifted touch areas, overlapping elements on the factory reset screen, and date/time input validation issues
3. Fixed accidental touches while swiping on the bookshelf, MOBI file deletion failures, long file paths overflowing the screen, stuck black jump buttons, and accidental taps on the last page of the font list
4. Fixed white margins around small EPUB covers when using lock-screen fill mode
5. Improved legacy Wi-Fi history import after upgrades to prioritize the primary network, avoid overwriting existing passwords, and retry automatically on next boot if saving fails
6. Fixed CrossPoint cross-device reading stats sync freezes, unmerged single-book reading time, and missed uploads when closing books; improved KOSync connection reuse and cloud task reliability
7. Fixed Cloud Sync QR scan and history page layout issues, KOSync verification, and OPDS page-turn highlighting


### 26120902 — released 2026-12-09

**26120901**

[Settings & System]
1. Added full support for OTF fonts across reading, system font creation, cloud push, file management, and Mini Apps, with optimized font caching and faster rendering
2. Unified the USB Mode screen typography and dark capsule exit button across all devices, and streamlined entering USB Mode from the Cloud Sync page without duplicate transition refreshes
3. Fixed an issue where lazy-loaded toolbox icons could clear the top status bar during partial redraws
4. Added CrossPoint Sync cross-device reading stats (including reading streaks) displayed on the home reading widget, and optimized home stats and sidebar recent-item refresh performance
5. Cloud Sync download failures now record and display specific error codes in the history popup for easier troubleshooting
6. Added automatic installation of recommended apps and fonts on the next boot with Wi-Fi after a factory reset
7. Fixed an issue where reinstalling a DRM store book failed to overwrite an old license file that could no longer be decrypted
[Reading]
1. Optimized EPUB page tables for very large chapters, improving long-distance jump and boundary page-turn responsiveness with lower memory usage
2. Fixed over-compression of paragraph spacing during page-fit layout by prioritizing line-gap adjustment first
3. Improved recognition, proportional scaling, and Night Shift compatibility for inline rare-character images and small images in EPUBs
4. Fixed dictionary lookup failures on French elisions (such as m', d', l', qu') and typographic apostrophes, with improved trailing punctuation trimming and highlight precision
5. Moved reading touch-lock, unlock, and bottom key-lock notifications to a compact bottom bar so they no longer block the center text
6. Fixed an issue where exiting inverted-vertical reading after a quick power-off/on resume could leave the system UI stuck in inverted-vertical orientation
7. Improved error messages when opening empty or unreadable TXT files instead of misreporting them as EPUB open failures
[Mini Apps]
1. Upgraded Mini App API to 2.42 with RSA signing and verification support (ctx.crypto:rsa_sign / rsa_verify)
2. Fixed an issue where 4-level grayscale refresh could degrade to monochrome after black-and-white frame commits or screen rotation, and improved Mini App font caching and prefetching


### 26120701 — released 2026-12-07

**26120702**

[Settings & System]1. Enabled the built-in 30 pt system font for reading and set 30 pt as the default system reading font
2. Updated the default Night Shift schedule to 23:59–06:30
3. Improved initial Wi-Fi provisioning and onboarding update checks to fix incomplete binding, connection drops across pages, and update check freezes
4. Optimized E-Ink display data streaming and grayscale rendering for smoother screen refreshes and faster response
5. Improved connection reuse and streaming verification for cloud sync and recommended app downloads, making cloud pages, reading record sync, and app downloads faster
[Reading]
1. Added Top/Bottom Page Margin controls on page 2 of the Reading Layout menu and aligned default margin presets
2. Fixed an issue under "Follow Book Styles" where horizontal page margins could be locked by a book's own styles, restoring full-range margin adjustment
3. Enhanced EPUB and vertical-mode rendering: added support for horizontal rules, nested list markers, strikethrough, table row borders, and vertical decorative boxes; improved title centering, image-in-box clipping, dark-background light-text readability fallback, and underline spacing
4. Sped up opening and reflowing very large or uncompressed (STORED) chapters to reduce long "Loading..." waits
5. Fixed an issue on X4 Pro where Chinese characters along the right edge could not be selected for dictionary lookup (tapping trailing punctuation now falls back to the preceding character)
[Mini Apps]
1. Expanded Bluetooth HID input support (API 2.41): added gamepad, single-point touch screen, PC sleep/wake/power control, additional keys, and keyboard LED status sync
2. Fixed repeated update prompts after an app was already updated, as well as status bar flickering and overly frequent progress bar redraws during updates
3. Added stability safeguards to prevent app freezes or infinite reboot loops after unexpected resets


### 26120403 — released 2026-12-05

[Settings & System]
1. Added a Wi-Fi scan pop-up: online features now let you select a network and enter the password on the spot
2. Added a "Regulatory & Certifications" page under "About Device"
3. Added an "Import Content" guide page to the first-time setup; recommended apps and input method dictionaries are now installed on first internet connection
[Reading]
1. Dictionary lookup now supports automatic detection of 2–3 word phrases, with selectable candidates
2. Added a "Follow Book Margins" toggle in Reading Settings
3. The status bar can now display the remaining reading time for the current chapter
4. Enabled "Anti-Aliased Single Refresh" by default on new devices
5. Smoother book opening and first page turn; fixed Spanish inverted punctuation (¡, ¿) and low opening quotation marks („, ‚) appearing orphaned at the end of a line
[Book Transfer & Sync (Beta)]
1. Added one-time data migration from CrossPoint Reader on first boot (reading progress, bookmarks, highlights, and Wi-Fi); the import entry is located under "Third-Party Platforms"
2. Refreshes the UI immediately after syncing CrossPoint bookmarks
[Mini-Apps]
1. Mini-apps set as the home screen now display their last screen first when returning home
2. Fixed an issue where 401 responses were reported as connection failures; added a reason prompt when installing unofficial apps from the Files page


### 26113003 — released 2026-11-30

**26113002**

[Settings and System]1. New system fonts: make font files into system fonts right on the reader, with faster creation/switching and smaller size; reading and system fonts share one list, up to 1,024 each
2. New system languages: Bengali, Hindi, and Burmese, with full text display
3. New "Boost brightness" switch in Settings > General > Advanced (starts at 20% min); 8 even color-temp steps; Control Center updates on shortcut frontlight toggles
4. New "Screenshot" combo (saves to SD card), plus "Power + Up" and "Power + Down" combos; bottom touch key double-tap can be set to "Lock screen"
5. Account page redesigned (App name/avatar, sync, bookmarks, excerpts); QR pairing page redesigned; new devices get a step-by-step first-run guide
6. Faster startup; unified pop-up style with smoother pop-ups and Control Center; gesture editing shows the real start area
7. Fix Bluetooth pairing (unbind prompt for bound devices, pairing stuck until restart), long-press power-on shutting down early, battery icon lag after unplugging, Wi-Fi screen ghosting, light-app lock screen unlock/ghosting bugs, and wireless icon flicker
[Reading]
1. Reading menu "More" redesigned as a 5-row list; Reading Progress "Jump to" adds Chapter and Full Book percentage modes
2. Excerpts: word-by-word selection, drag handles to adjust, long-press a book to clear bookmarks or excerpts; fix false overlap warnings
3. New "Left align + hyphenation" for English; first-line indent applies to Chinese and English alike; side key long-press can be set to "Sync reading"
4. Fix slow font switching in Japanese books, garbled first page after reset, collection links jumping wrong, leftover cache or lost reading time on delete, stale home progress on exit, and Bluetooth turning on while reading
[Bookshelf and Files]
1. Bookshelf defaults to All books by Recently added (migrated once); long-press a book for details; tap the Stats tab again to return to Bookshelf
2. Fix "No SD card" startup flash, invisible Files type filter, and folders showing counts but empty inside
[Transfer and Sync (Beta)]
1. CrossPoint Sync: two-way excerpt sync and merged streak days across devices; smoother transfers
[Light Apps]
1. Support Bluetooth input devices (touchpad, mouse, keyboard, media keys), microphone, and larger images
2. Prompt to turn on Bluetooth instead of borrowing silently; fix scan/connect blocked by page turner, short-press Back crash, and show versions in error pop-ups


### 26112401 — released 2026-11-24

**26112402**

[Settings and System]1. Finer front-light dimming, reduced flicker2. New Russian keyboard; Wi-Fi password keyboard supports long-press accents3. Fix saved Wi-Fi networks being cleared when reading them fails at boot[Reading]1. Complex scripts (Hindi, Punjabi, Thai, Lao, Khmer, Burmese, Tibetan) are now shaped correctly, with proper line breaking2. Bionic reading now supports Cyrillic and Greek, with bolder word beginnings3. New "Reading statistics" switch in Reading settings; when off, nothing is recorded or uploaded4. Improved TXT chapter detection and English line merging5. Fix EPUB contents showing tags as text, dark-background CSS text (speech bubbles) not showing, and Calibre-converted footnote icons cutting paragraphs6. Fix the top-right battery being erased after removing a bookmark with the status bar on top[Bookshelf and Files]1. After a Calibre transfer you can go straight to the bookshelf, with new books listed first2. Fix missing bookshelf covers; the Files page shows folder counts only after the index is verified[Transfer and Sync (Beta)]1. New "CrossPoint Sync" in Third-party platforms: sync reading stats, excerpts, bookmarks and exact position[Light Apps]1. Light app package size limit raised to 128 MB


### 26111201 — released 2026-11-12

[Reading]1. Each chapter in TXT novels now starts on a new page. "Go to" is also available while the table of contents is still being generated.2. Fixed page-turning and page-number inconsistencies in TXT books after changing fonts or layout settings, or jumping to a distant location.3. The page count for the current chapter now appears as soon as a book opens.4. Reading progress and settings save faster, with smoother page turns.5. Bold and italic fonts can now be selected individually as the main reading font.[Home Screen & Bookshelf]6. Fixed the "Currently Reading" count on the home screen so deleted books are no longer counted.7. Fixed an issue where the screen could turn white after being idle with the lock screen clock disabled.[Toolbox]8. Tools can now update content over the network while the screen is locked.9. Tools now support larger network request payloads for compatibility with more online services.10. Fixed an issue where larger tools could fail to open due to insufficient memory.11. Fixed an issue where a confirmation dialog could remain on the home screen after exiting a tool by holding the Home button.[Other]12. Fixed Chinese input not working in OPDS catalogs.13. Fixed an issue preventing files and folders marked as read-only on the microSD card from being deleted.14. Fixed an issue where transparent wallpapers would occasionally fail to work at shutdown.15. Reduced occasional gray speckling on the screen after shutdown.


### 26110201 — released 2026-11-03

[Reading]
1. Gestures: swipe up/down along the left or right edge to adjust color temperature, brightness, font size or reading progress; swipe up/down inside the screen to turn pages or open the reading menu or control center
2. New "One-pass anti-aliasing" switch in the More menu
3. TTF body text now uses true bold/italic for Latin text
4. Excerpts in the table of contents are grouped and collapsible by chapter
5. When a book fails to open, the reason is now shown
6. Fix CSS bold/italic inheritance and gray text not showing on black-and-white screens
7. Fix wrong page after jumping to a chapter in EPUB, and unclickable chapters in TXT books with short chapters
8. Latin keyboard: long-press a letter to pick accented variants
[Bookshelf]
1. Faster cover loading and page flipping
2. New devices now start on the Desktop by default; fix Back on the bookshelf not returning to the Desktop
[Settings and System]
1. Bottom touch long-press can now toggle the front light
2. Faster power on/off
3. Toolbox is always shown in the sidebar, no unlock needed
[Light Apps]
1. New APIs: keep-awake, screen orientation, network requests, system fonts, richer UI kit, on-device inference
2. Fix running out of memory in a light app restarting the device
3. Fix PNG transparency lost when decoding images
[Interconnect]
1. Reading edge-swipe settings can now be changed from the phone App
2. Fix Bluetooth pairing and reconnecting being rejected after boot, and re-binding failing after the phone forgot the reader
3. Fix an unrecognized command dropping the whole connection, and a renamed reader not showing its new name right away


### 26102401 — released 2026-10-24

**26102402**

[Reading]1. Japanese ruby is smaller and no longer leaves wide gaps in words; it can extend over neighboring kana, and compound readings are grouped[Transfer and Sync (Beta)]1. KOSync no longer shows a false "Sync failed" when you turn pages during a sync, and the first network failure now retries quietly[Settings and System]1. Fix the SD card failing to mount after exiting USB transfer or a soft restart2. Fix the device restarting while cloud sync downloads a large file


### 26102302 — released 2026-10-23

[Reading]1. Footnotes are recognized in more books2. EPUB shows ruby annotations (pinyin, furigana) above the text3. Tapping near the page edges now also turns pages or opens the menu[Files and Search]1. Tap a .ttf file on the Files page to preview the font2. Keyboard confirm key and close icons redrawn; after folding the keyboard in search, tap the input box to bring it back[Transfer and Sync (Beta)]1. Cloud sync can set a pushed image as the power-off wallpaper2. Cloud sync: fix long-name downloads switching endlessly between "Downloading" and "Queued", with automatic retries; the history page opens faster; long-press an unfinished task to cancel or delete it; a message now appears when uploading reading data fails[Settings and System]1. The status bar no longer shows the SD card icon2. Fix text gradually turning gray after repeatedly opening and closing popups or staying on one page; turn on Settings > Display & Personalization > Image mode: External to use it


### 26102201 — released 2026-10-22

[Reading]1. New "Back to previous position": after jumping via the contents, progress panel, bookmarks, excerpts or links, a button in the reading menu takes you back to the page you were on2. Links inside a book now work when tapped, and footnote popups handle back-links better3. Chinese punctuation spacing tightened: no more wide gaps between adjacent punctuation marks, and "——" and "……" no longer split across lines4. Layout improvements: ruby annotations no longer mix into the text, table cells are separated, publisher page breaks work, section titles no longer get stranded at the bottom of a page, and justified text no longer separates punctuation from its characters5. Fix English words such as "through" being split into "thr-ough"6. Font list page redesigned: larger cells and a download button at the top right; when it is empty, it tells you to put fonts in /Fonts or /Pushed Fonts, or download them7. TTF anti-aliasing option "B/W" is now called "Off", and it is off by default when a book is first switched to a TTF font[Files and Search]1. Redesigned keyboard: caps key moved into the letter rows, and the switch, fold and checkmark icons redrawn2. Press and hold the switch key for half a second to open the keyboard list, no need to lift your finger[Transfer and Sync (Beta)]1. OPDS and KOSync can now trust a self-signed certificate from a confirmation page; the certificate bundle now covers more root certificates (such as those used by Project Gutenberg)2. Fix cloud sync downloads of files with long names switching endlessly between "Downloading" and "Queued"; failed downloads now retry up to 3 times3. The cloud sync history page opens faster and its tabs are easier to tap4. Long-press an unfinished task on the cloud sync page to cancel or delete it[Settings and System]1. "Boot into" now defaults to "Last page"2. After choosing the language on first boot, the device goes straight to Wi-Fi setup over Bluetooth3. Fix long text in system dialogs running past the edge of the card


### 261021 — released 2026-10-20

[Reading]1. New reading tap layout: tap the upper part of the page to turn forward and the bottom strip to open the menu; the layout cards in Settings are now paged and can be swiped2. XTC books now record reading time and stats like EPUB3. Fix TTF text turning gray at the lowest weight settings4. Fix some EPUBs with unusual or very long internal file names failing to open[Transfer and Sync (Beta)]1. Cloud sync now uploads reading progress for TXT and XTC books too2. Fix reading progress not being uploaded when you return to the spot where the book was opened[Settings and System]1. Short-press power off can now keep the device in standby ("Faster power-on, slightly more drain"); it still fully powers off on low battery or after 7 days2. New firmware flashing from the SD card: hold Power + both side keys for 5 seconds at power-on


### 261020 — released 2026-10-20

[Reading]Footnote links in EPUBs now open a popup with the note text[Files and Search]New touch search on the Files page: find Chinese file names with English or pinyinNew multi-language keyboard with a candidate bar, and a bigger pinyin dictionarySettings > General > Keyboard: the China version only offers Simplified, Traditional and English keyboards[Home Screen]New desktop styles: bookshelf and app tray, clock, sunrise/sunset and moon phase, and picture cards; reading stat cards open the stats page when tappedDesktop lock screen: the battery is always shown, and plugging in or unplugging the charger refreshes the top bar immediately[Transfer and Sync (Beta)]Cloud sync downloads retry automatically on weak Wi-Fi, and no longer loop forever on a stale resume pointKOSync progress matching with KOReader is more accurate[Settings and System]Fix cloud binding QR code not showing in some casesFix curly quotes, ellipsis and currency symbols showing as boxes in system text, and Thai tone marks overlappingFix the device name not matching the cloud nickname on the About page after binding


### 261017 — released 2026-10-19

[Reading]Books protected by DRM now show a "This book is protected by DRM" message when they fail to openFix a TXT book being treated as empty after a brief failure on page 1The font list now always starts with the system font; if a TTF font is missing, the system font is used for display and layoutPowering off while reading in landscape: a transparent custom wallpaper is now overlaid on the book page in landscape, with grayscale, and is much fasterBefore powering off, the default wallpaper, non-PNG custom wallpapers and EPUB covers get a full black-and-white refresh first[Transfer and Sync (Beta)]KOSync supports HTTP Basic login, address auto-completion and trusting self-signed certificates[Settings and System]New boot password (4 digits) in Settings > GeneralKeys and Interactions: new power button double-press (cloud sync by default)The power on/off dialog now shows an "Power off only" subtitle on short pressAuto power-off no longer triggers during downloads or transfersFix the page turner failing to connect, and switching page turners only changing the name without reconnectingFix occasional crashes in the Wi-Fi / Bluetooth listsLower memory usage for better stability


### 261016 — released 2026-10-16

**999999**

[Reading]Books protected by DRM now show a "This book is protected by DRM" message when they fail to openFix a TXT book being treated as empty after a brief failure on page 1The font list now always starts with the system font; if a TTF font is missing, the system font is used for display and layoutPowering off while reading in landscape: a transparent custom wallpaper is now overlaid on the book page in landscape, with grayscale, and is much faster[Transfer and Sync (Beta)]KOSync supports HTTP Basic login, address auto-completion and trusting self-signed certificates[Settings and System]Auto power-off no longer triggers during downloads or transfersFix the page turner failing to connect, and switching page turners only changing the name without reconnectingFix occasional crashes in the Wi-Fi / Bluetooth listsLower memory usage for better stability


## XTEINK X4 (`ESP32C3`)


### V6.5.4 — released 2026-10-22

1. Fixed "Back to Current" returning to a page from about a minute earlier after an index rebuild.
2. Fixed the last line of each page missing its underline when underlining is enabled.
3. Fixed page turning sometimes skipping two pages; press-and-hold paging now starts only after the full long-press duration.
4. Faster power-on and power-off; cold boot no longer wastes time waiting for the SD card.
5. Fixed the power button failing to turn the device back on after shutting down from the boot-password screen.


### V6.5.1 — released 2026-10-15

- Fixed cloud sync failures caused by queued reading records.
- Improved SD card write and low-voltage protection.
- Fixed other known bugs.


### V6.4.2 — released 2026-10-12

Fixed several known issues and improved system stability.


## XTEINK X3 (`ESP32C3_X3`)


### V6.5.1 — released 2026-10-15

- Fixed cloud sync failures caused by queued reading records.
- Improved SD card write and low-voltage protection.
- Fixed other known bugs.


### V6.4.2 — released 2026-10-12

Fixed several known issues and improved system stability.


## XTEINK X4Classic (`ESP32S3_X4_CLA`)


### 20261212 — released 2026-12-11

Fixed several issues:
1. Short-press unlock is set, but the app still can only be unlocked with a long press
2. Unable to scroll up or down within the app
3. The bottom button instructions are not hidden as expected, etc.


### 20261211 — released 2026-12-09

[Reading]
1. New footnote mode: Switch between footnotes on this page one by one. Single-line footnotes are displayed in a bottom hint bar; press the Back key to exit.
2. New dictionary lookup entry: Word lookup now supports automatic recognition of 2- to 3-word phrases and candidate switching; definitions are displayed with line breaks by word.
3. Layout and display: The layout menu now includes options to adjust the top and bottom margins.
[Settings]
1. Automatic screen calibration: A screen calibration entry has been added to Display & Personalization, and grayscale anti-aliasing and ghosting on the screen have been further optimized.
[Apps]
1. The app list now supports installing apps by entering a 6-digit installation code.
[Bug Fixes]
1. Fixed issues including a flash of “No SD card detected” and “Building index 0%” when entering the bookshelf on startup.


### 20261203 — released 2026-12-03

【Screen and Battery Life】
1. When powered by battery, the six-grid home screen can enter power-saving mode normally, and the standby power consumption is even lower.
【Reading Experience】
1. Added two ways for reading progress jump: "Chapter Jump" and "Full Text Jump".
2. Texts in Hindi, Bengali, Thai, and Burmese can now be displayed correctly.
3. Added "Left Alignment + Conjunction" alignment method for English layout.
【Bookshelf and Menu】
1. The bookshelf defaults to showing all books, sorted by the most recent addition.
【Sharing and Connectivity】
1. Settings - Network and Connection: Added "Third-party Platform", where OPDS, Calibre, KOReader, and CrossPoint are all gathered.
2. Cloud synchronization history now includes "Only Delete Records".
【Other】
1. Settings - Display and Personalization - System Font: You can convert the font files on the memory card into system fonts and adjust the thickness and size, etc.
2. Settings - About Device, added a usage guide.
3. Fixed several bugs, such as when disconnecting from the internet, it will automatically switch back to the Wi-Fi and Bluetooth that were opened by the internet connection.


### 20261124 — released 2026-11-24

**99999999**

【Screen and Battery Life】
1. Refresh Mode: Three new levels have been added - less ghosting, balanced (recommended), and less flickering. You can customize based on your usage habits. Note: <Less flickering> will reduce the full-screen refresh rate, making it easier to accumulate ghosting; prolonged non-refreshing may affect the screen lifespan (Settings > Display and Personalization)
2. Device Battery Life: Optimized power-saving strategies. WiFi and Bluetooth are enabled on demand by default, and automatically turn off during idle. To maintain continuous connection, you can go to "Settings > General > Advanced" to turn on the performance mode.
3. Lock Screen and Unlock: Optimized lock screen and unlock logic, adding lock screen interface settings items (Settings > General)
【Bookshelf and Menu】
1. Bookshelf: Added "Bookshelf Customization" option, allowing you to switch between recently read / all books, sorting/sorting methods, switching between grid/list views, quick page flipping, etc. (Long press left/right keys to quickly flip to the previous/next page)
2. Favorites: Added "Favorites" management function. Long press on bookshelf items to add to favorites (Bookshelf > Favorites)
3. Toolbox: Added sorting, font, etc. custom operations; added folder organization, long press on application to perform folder operations (Home > Toolbox)
【Syncing and Connectivity】
1. Wireless LAN: Optimized wireless connection, added Wi-Fi signal strength display, automatic sorting, the smaller the number, the stronger the signal (Settings > Network and Connections > Wireless LAN)
2. New CrossPoint extension synchronization: Reading statistics, notes, bookmarks can be synchronized between different devices (Settings > Network and Connections)
【Other】
1. Added pinyin input: Input box interface supports pinyin, Chinese-English switching, long press "Back" to continuously delete characters, etc. (Settings > General > Keyboard > Download Dictionaries)
2. Pre-installed recommended toolbox and fonts


### 20261118 — released 2026-11-17

**99999999**

[NEW FEATURES]1.After an update, the device restarts on its own, connects to Wi-Fi automatically, and installs several recommended mini-apps: anything already installed is skipped, and they can be launched from the Toolbox.


### 20261116 — released 2026-11-16

**99999999**

I. New Features
1. Sorting in Files: by name / modified time / size / type, ascending or descending (double-press Select).2. Page-turn on hold: hold Left / Right in Files to turn a whole page, wrapping at the first and last page; a short press still moves one row.3. The More menu in Reading adds Bionic Reading, an in-book image toggle and center-aligned text, regrouped into Body / Display / Paging.4. The font list is grouped by font family; the bold and italic faces can be chosen individually as body text (Reading - Layout - Font).5. TXT files can start chapters on a new page, with the current chapter's page count and direct chapter jumps.6. Toolbox: double-press Select to open settings and change sorting (name / recently used / custom) or the tool font.7. Toolbox supports sort-mode switching and folder organization; long-press a tool to move it, move it into a folder, or uninstall it.8. With the dynamic home layout, tools and recently used items can be placed on the home screen.9. Support for more Bluetooth page-turner models.10. Deleting read-only files and folders is now supported.
II. Improvements
1. Smoother page turns and progress saving.2. Reading statistics no longer lose records and have no row limit.3. Russian, Polish, Thai and other languages no longer show garbled characters or broken line wrapping.4. Book covers no longer wash out when opening a book.5. The power-off screen no longer goes dark on models with UC8179 / UC8279 panels.
III. Bug Fixes
1. The Files sort panel is centered and consistent with system dialogs, with no more black patches or empty rows.2. With the bottom key hints turned off, the table of contents, function bar, font picker, USB exit and About screens are laid out correctly again.3. After customizing keys, the bottom hints show your keys, settings pages no longer misalign, and the toolbox naming is consistent.4. The first screen of Files no longer flashes white.
IV. Upgrade Notes
1. The default home screen is reset to the new home after upgrading, overriding your previous choice (shelf, files, etc.). You can set it again in Settings - General - Default Home; it will not be overridden again afterwards.2. Books and reading records are not deleted; reading statistics and progress are preserved.


### 20261111 — released 2026-11-11

I. System & Interface
Updated the home screen layout.
Fixed an issue where the power-off wallpaper did not match the home screen shown after double-pressing the Back button when “Home Screen” was selected as the wallpaper.
Fixed overlapping text and an issue that prevented the selection from moving down with the buttons on the Favorites page.
II. Ink app
Fixed a display issue with global button hints in Ink Apps.
Fixed an issue when setting the lock screen from the Clock app.
III. Reading & Layout
Updated the reading layout settings screen.
Added a multiplier option for chapter jumps.
Fixed an issue that prevented jumping to chapters or bookmarks in TXT books in landscape mode.


### 20261106 — released 2026-11-07

【New Features & Improvements】
1.Power & Display: Added instant power on and off, and flicker-free anti-aliasing.
2.Toolbox: Enabled access to the Toolbox with support for a selection of lightweight apps. More apps will be supported in future updates.
3.Reading Messages & Excerpts: When a book fails to open, the reader now explains why. The Excerpts tab in the table of contents now groups excerpts by chapter, with expandable and collapsible sections.
4.Fonts & Layout: When using TTF fonts, Latin text uses the font family’s own bold and italic faces when available. Brackets such as 〚〛〘〙 are excluded from punctuation compression to avoid extra space at line endings.
5.TXT Reading Position: Resuming a TXT book now lays out the text from the start of the last-read page, restoring your place more accurately.
6.Heading Detection: Added support for numbered headings and a length limit to reduce cases where body text is mistaken for a heading.
【Bug Fixes】
1.Fixed Bluetooth pairing and reconnection being rejected at startup, crashes when migrating existing pairings after a Bluetooth restart, and old pairing records on the phone blocking a new pairing.
2.Fixed Shake to Turn Page being disabled by Power Saving Mode. Both features can now be used together.
3.Fixed inaccurate battery level readings.
4.Fixed CSS bold and italic styles failing to inherit from parent elements, and gray text disappearing on the monochrome display.
5.Fixed missing or clipped labels in the reading footer when reading in Japanese.
6.Fixed some very short TXT chapters not opening from the table of contents after it finished generating.
7.Fixed an issue where turning the page after jumping to a chapter in an EPUB could skip ahead unexpectedly.
8.Fixed reading underlines being drawn over the book title.


### 20261105 — released 2026-11-05

【Improvements】
1.Refined the interface and interaction details for a smoother experience.
【Bug Fixes】
1.Fixed folder display issues.
2.Fixed an issue preventing books from being deleted from the bookshelf.
3.Fixed an issue with the Shake to Turn Page unavailability message when Power Saving Mode was enabled.
4.Fixed bookmark navigation not working when reading in landscape mode.


### 20261030 — released 2026-10-30

【New Features & Improvements】
1.Added vertical reading for Chinese and Japanese books, including TXT files. 2.Choose Auto, Horizontal, or Vertical under More → Text Direction.
3.Improved EPUB style compatibility, including @import stylesheets, large stylesheets, and drop caps, for better rendering of complex layouts.
4.Changed the TTF font size range to 20–64 px, adjustable in 2 px increments.
5.Added Power Saving Mode.
6.Added file counts for folders in the file browser and a progress bar during indexing.
7.Updated the UI design and refined the interface.
【Bug Fixes】
1.Fixed garbled text and chapter heading recognition issues in GBK-encoded TXT files.
2.Fixed extra blank pages at chapter endings.
3.Fixed gray rendering on black-and-white screens, such as menus and the bookshelf, after extended reading with TTF anti-aliasing enabled.
4.Fixed device freezes during Cloud Sync downloads.


### 20261023 — released 2026-10-24

New Features & Improvements
Added support for ruby annotations and tables in compatible books, with improved punctuation alignment.
Added direct TTF font previews in Cloud Sync History and File Manager.
Improved text layout, including word wrapping to prevent English words from being split across lines.
Refined the system interface and interactions for a more polished, intuitive experience.
Added options to delete and retry Cloud Sync tasks, with improved download stability.
Bug Fixes
Fixed an issue preventing shake-to-turn-page from being enabled for XTC files.
Fixed repeated Cloud Sync download failures and flickering long filenames.
What's New
1.Added Short-Press Power On, which uses slightly more power. You can turn it on under Settings → General → Power On/Off. After 7 days of inactivity, the device requires a long press to power on.
2.Refined the button guide at the bottom of the screen and the Settings interface for a smoother experience.
Fixes & Improvements
1.Improved the rendering of thin TTF fonts, whose edges looked blurry.
2.Fixed repeated download failures in Cloud Sync.
3.Fixed an issue where books with certain special characters in their names would not open.
4.Fixed a missing low-battery warning.
5.Fixed an issue where pages could not be turned in the XTCZ table of contents.
6.Fixed an issue where Shake to Turn Page stopped working after opening a new book.


### 20261021 — released 2026-10-21

**99999999**

What's New1.Added Short-Press Power On, which uses slightly more power. You can turn it on under Settings → General → Power On/Off. After 7 days of inactivity, the device requires a long press to power on.
2.Refined the button guide at the bottom of the screen and the Settings interface for a smoother experience.
Fixes & Improvements
1.Improved the rendering of thin TTF fonts, whose edges looked blurry.
2.Fixed repeated download failures in Cloud Sync.
3.Fixed an issue where books with certain special characters in their names would not open.
4.Fixed a missing low-battery warning.
5.Fixed an issue where pages could not be turned in the XTCZ table of contents.
6.Fixed an issue where Shake to Turn Page stopped working after opening a new book.


### 20261019 — released 2026-10-19

1.Fixed an issue where the existing startup password was incorrectly rejected after an update. On the startup password screen, press and hold both side buttons simultaneously for 30 seconds to bypass the password and enter the system.2.Fixed a missing status bar at the top of the chapter page in landscape reading mode.3.Improved the underline selection interface and interactions.4.Fixed the position of the file format badge on the Continue Reading card.


### 20261018 — released 2026-10-18

ReadingImproved paging behavior in the Contents list and added a chapter jump action.Added customizable underline styles.SettingsButtons — Key shortcuts are now customizable, including key combinations and double-tap actions.Display — Added Night Shift, which switches dark mode on and off automatically at the configured times.General — Added Default home and related options.Network — Added OPDS catalogs, KOReader progress sync, and Calibre wireless transfer.


### 20261016 — released 2026-10-16

TTF only; no BIN/XTF/MOBI. Settings reset; reading progress may be lost. SD card files are unaffected. Back up first.
1.Fixed unexpected shutdowns when using shake-to-turn pages.2.Fixed incorrect orientation of power-off wallpapers using transparent book covers.3.Improved the startup password screen and controls.4.Added online font downloads in Reading > Layout when no TTF fonts are installed.5.Fixed an issue with customizing the bottom button.6.Removed sleep mode.


### 20261013 — released 2026-10-14

**20261014**

- Important: Upgrading may reset system settings and, in some cases, cause reading progress to be lost. Files on your SD card will not be affected. We recommend backing up important data before upgrading.
- Welcome to the redesigned XT Licorice firmware, with new features and experiences to explore. Some issues may remain, and we’ll continue to improve the firmware with regular updates based on your feedback.


### V7.2.3 — released 2026-10-14

- Bug fixes and preparations for upgrading to XT Licorice.
- How to upgrade:​ Go to Settings – Upgrade to a new version. Once the upgrade is finished, please restart your device manually.

