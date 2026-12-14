// Reference scenes of the C++ UI elements (src/ui/Elements.cpp) for crates/paperust-ui.
//
//   ui_oracle DIR    draw every scene to DIR/<scene>.pbm (panel-native bits, portrait screen)
//
// The scenes are repeated in crates/paperust-ui/tests/elements.rs; keep both in step.
#include <GfxRenderer.h>

#include <cstdio>
#include <cstring>
#include <fstream>
#include <string>

#include "Host.h"
#include "Theme.h"
#include "apps/ClockApp.h"
#include "ui/Elements.h"
#include "ui/views/Game2048View.h"
#include "ui/views/HomeView.h"
#include "ui/views/UtilityViews.h"
// drawQRCode is file-local in NetworkViews.cpp: compiled here instead of on its own.
#include "ui/views/NetworkViews.cpp"

namespace {

bool writePbm(const std::string& path, const papyrix::hal::Display& display) {
  std::ofstream file(path, std::ios::binary);
  file << "P4\n" << display.getDisplayWidth() << ' ' << display.getDisplayHeight() << '\n';
  const size_t size = static_cast<size_t>(display.getDisplayWidthBytes()) * display.getDisplayHeight();
  for (size_t i = 0; i < size; ++i) file.put(static_cast<char>(~display.getFrameBuffer()[i]));
  return static_cast<bool>(file);
}

using Draw = void (*)(GfxRenderer&, const Theme&);

constexpr int QR_BOX = ui::QR_MODULES * ui::QR_MODULE_SIZE + 2 * ui::QR_PADDING;

struct Scene {
  const char* name;
  bool dark;
  Draw draw;
};

const Scene SCENES[] = {
    {"title", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::title(r, t, 20, "Library");
       ui::brandTitle(r, t, 60, "PapyriX");
     }},
    {"menu", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::menuItem(r, t, 100, "Continue reading", false);
       ui::menuItem(r, t, 130, "Settings", true);
     }},
    {"menu_dark", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::menuItem(r, t, 100, "Continue reading", false);
       ui::menuItem(r, t, 130, "Settings", true);
     }},
    {"toggle", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::toggle(r, t, 100, "Hyphenation", true, false);
       ui::toggle(r, t, 130, "Text smoothing", false, true);
     }},
    {"enum", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::enumValue(r, t, 100, "Font size", "Medium", false, 30);
       ui::enumValue(r, t, 130, "Размер шрифта", "Крупный", true, 40);
     }},
    {"progress", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::progress(r, t, 100, 3, 7);
       ui::progress(r, t, 200, 0, 0);
       ui::progress(r, t, 300, 7, 7);
     }},
    {"text", false, [](GfxRenderer& r, const Theme& t) { ui::text(r, t, 100, "A plain line of text"); }},
    {"battery", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::battery(r, t, 20, 50, 75, false);
       ui::battery(r, t, 20, 100, -1, false);
       ui::battery(r, t, 20, 150, 100, true);
       ui::batteryIcon(r, t, 200, 50, 60, false);
       ui::batteryIcon(r, t, 200, 100, 5, true);
       ui::batteryIcon(r, t, 200, 150, 140, false);
     }},
    {"battery_dark", true, [](GfxRenderer& r, const Theme& t) { ui::battery(r, t, 20, 150, 40, true); }},
    {"status_bar", false, [](GfxRenderer& r, const Theme& t) { ui::statusBar(r, t, 12, 340, 4); }},
    {"files", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::fileEntry(r, t, 100, "Фантастика", true, false);
       ui::fileEntry(r, t, 130,
                     "A very long file name that does not fit into the row of the list at all, really.epub",
                     false, true);
       ui::fileEntry(r, t, 160, "short.txt", false, false);
     }},
    {"chapters", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::chapterItem(r, t, t.uiFontId, 100, "Chapter One", 0, false, true);
       ui::chapterItem(r, t, t.readerFontId, 130,
                       "Глава вторая, в которой название длиннее строки и обрезается многоточием", 2, true,
                       false);
       ui::chapterItem(r, t, t.uiFontId, 160, "Deep", 34, true, true);
     }},
    {"wifi", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::wifiEntry(r, t, 100, "HomeNet", 80, true, false);
       ui::wifiEntry(r, t, 130, "A network with a name much longer than the row", 30, false, true);
     }},
    {"placeholder", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::bookPlaceholder(r, t, 40, 100, 400, 500);
       ui::bookPlaceholder(r, t, 40, 650, 120, 140);
       ui::bookPlaceholder(r, t, 300, 650, 30, 30);
     }},
    {"overlay", false, [](GfxRenderer& r, const Theme& t) { ui::overlayBox(r, t, t.uiFontId, 300, "Saved"); }},
    {"two_columns", false, [](GfxRenderer& r, const Theme& t) { ui::twoColumnRow(r, t, 100, "Battery", "84%"); }},
    {"reader_status", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::ReaderStatusBarData data{12, 340, "The Count of Monte Cristo, volume one of five", 75, 1, false};
       ui::readerStatusBar(r, t, 10, 10, 40, data);
     }},
    {"reader_status_partial", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::ReaderStatusBarData data{3, 0, "Short", -1, 1, true};
       ui::readerStatusBar(r, t, 10, 10, 30, data);
       ui::ReaderStatusBarData partial{3, 90, "\xD9\x85\xD8\xB1\xD8\xAD\xD8\xA8\xD8\xA7 \xD8\xA8\xD8\xA7\xD9\x84\xD8\xB9"
                                              "\xD8\xA7\xD9\x84\xD9\x85 \xD9\x85\xD8\xB1\xD8\xAD\xD8\xA8\xD8\xA7 "
                                              "\xD8\xA8\xD8\xA7\xD9\x84\xD8\xB9\xD8\xA7\xD9\x84\xD9\x85 x",
                                     100, 1, true};
       ui::readerStatusBar(r, t, 200, 10, 60, partial);
       ui::ReaderStatusBarData hidden{1, 1, "Hidden", 50, 0, false};
       ui::readerStatusBar(r, t, 10, 10, 100, hidden);
     }},
    {"dark_rows", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::toggle(r, t, 100, "Hyphenation", true, false);
       ui::fileEntry(r, t, 130, "Folder", true, false);
       ui::fileEntry(r, t, 160, "book.epub", false, true);
       ui::wifiEntry(r, t, 190, "Net", 100, true, true);
       ui::wifiEntry(r, t, 220, "Weak", 0, false, false);
       ui::overlayBox(r, t, t.uiFontId, 300, "Saved");
       ui::bookPlaceholder(r, t, 40, 400, 200, 250);
     }},
    {"progress_edges", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::progress(r, t, 100, 9, 7);
       ui::progress(r, t, 200, -3, 7);
       ui::progress(r, t, 300, 3, -7);
     }},
    {"battery_levels", false,
     [](GfxRenderer& r, const Theme& t) {
       const int levels[] = {0, 12, 13, 37, 38, 62, 63, 87, 88};
       for (int i = 0; i < 9; ++i) ui::batteryIcon(r, t, 10 + (i % 5) * 50, 50 + (i / 5) * 40, levels[i], i % 2 == 1);
     }},
    {"placeholder_sweep", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::bookPlaceholder(r, t, 10, 10, 50, 50);
       ui::bookPlaceholder(r, t, 70, 10, 57, 73);
       ui::bookPlaceholder(r, t, 140, 10, 333, 333);
       ui::bookPlaceholder(r, t, 10, 360, 401, 90);
       ui::bookPlaceholder(r, t, 10, 460, 460, 300);
     }},
    {"wide", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::enumValue(r, t, 100, "Label",
                     "A value far wider than the row could ever hold, so it starts left of the screen", false, 30);
       ui::overlayBox(r, t, t.uiFontId, 300,
                      "A message much wider than the screen of the reader, so the box starts off screen");
     }},
    {"bytes", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::fileEntry(r, t, 100, "bad \xE2\x82 utf8 \xFF name", false, false);
       ui::fileEntry(r, t, 130, "abc\0def", true, false);
       ui::wifiEntry(r, t, 160, "ss\xFFid\0hidden", 50, false, false);
       ui::fileEntry(r, t, 190, "\xD0\x9E\xD1\x87\xD0\xB5\xD0\xBD\xD1\x8C \xD0\xB4\xD0\xBB\xD0\xB8\xD0\xBD\xD0\xBD\xD0\xBE\xD0\xB5 \xD0\xBD\xD0\xB0\xD0\xB7\xD0\xB2\xD0\xB0\xD0\xBD\xD0\xB8\xD0\xB5 \xD0\xBF\xD0\xB0\xD0\xBF\xD0\xBA\xD0\xB8, \xD0\xBA\xD0\xBE\xD1\x82\xD0\xBE\xD1\x80\xD0\xBE\xD0\xB5 \xD0\xB7\xD0\xB0\xD0\xB2\xD0\xB5\xD0\xB4\xD0\xBE\xD0\xBC\xD0\xBE \xD0\xB4\xD0\xBB\xD0\xB8\xD0\xBD\xD0\xBD\xD0\xB5\xD0\xB5 \xD1\x81\xD1\x82\xD0\xB0 \xD1\x82\xD1\x80\xD0\xB8\xD0\xB4\xD1\x86\xD0\xB0\xD1\x82\xD0\xB8 \xD0\xBE\xD0\xB4\xD0\xBD\xD0\xBE\xD0\xB3\xD0\xBE \xD0\xB1\xD0\xB0\xD0\xB9\xD1\x82\xD0\xB0 \xD0\xB2 UTF-8", true, false);
     }},
    {"thai_status", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::ReaderStatusBarData data{5, 50, "\xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7 \xE0\xB8\x9B\xE0\xB8\xB4\xE0\xB9\x88\xE0\xB8\x99 \xE0\xB8\x81\xE0\xB8\xB8\xE0\xB9\x89\xE0\xB8\x87 \xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7 \xE0\xB8\x9B\xE0\xB8\xB4\xE0\xB9\x88\xE0\xB8\x99 \xE0\xB8\x81\xE0\xB8\xB8\xE0\xB9\x89\xE0\xB8\x87", 33, 1, false};
       ui::readerStatusBar(r, t, 10, 10, 40, data);
     }},
    {"landscape", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::title(r, t, 20, "Library");
       ui::progress(r, t, 100, 2, 5);
       ui::overlayBox(r, t, t.uiFontId, 200, "Saved");
       ui::fileEntry(r, t, 300, "A long name that is cut at the right edge of the landscape row of the list.epub", false,
                     true);
     }},
    {"wrapped", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::textWrapped(r, t, 100, "Laying out a book takes a while: supercalifragilisticexpialidociousextraordinarilylongwordthatneverends and then the rest of the sentence goes on for quite a few more words than fit", 4);
       ui::centeredText(r, t, 300, "Centered text that wraps onto a second line because it is quite long indeed and more");
       ui::textWrapped(r, t, 400, "\xD0\x9F\xD0\xBE\xD0\xB6\xD0\xB0\xD0\xBB\xD1\x83\xD0\xB9\xD1\x81\xD1\x82\xD0\xB0, \xD0\xBF\xD0\xBE\xD0\xB4\xD0\xBE\xD0\xB6\xD0\xB4\xD0\xB8\xD1\x82\xD0\xB5: \xD0\xBA\xD0\xBD\xD0\xB8\xD0\xB3\xD0\xB0 \xD1\x80\xD0\xB0\xD1\x81\xD0\xBA\xD0\xBB\xD0\xB0\xD0\xB4\xD1\x8B\xD0\xB2\xD0\xB0\xD0\xB5\xD1\x82\xD1\x81\xD1\x8F \xD0\xB7\xD0\xB0\xD0\xBD\xD0\xBE\xD0\xB2\xD0\xBE, \xD0\xB0 \xD0\xBE\xD1\x87\xD0\xB5\xD0\xBD\xD1\x8C-\xD0\xBE\xD1\x87\xD0\xB5\xD0\xBD\xD1\x8C-\xD0\xB4\xD0\xBB\xD0\xB8\xD0\xBD\xD0\xBD\xD0\xBE\xD0\xB5\xD1\x81\xD0\xBB\xD0\xBE\xD0\xB2\xD0\xBE\xD0\xB1\xD0\xB5\xD0\xB7\xD0\xBF\xD1\x80\xD0\xBE\xD0\xB1\xD0\xB5\xD0\xBB\xD0\xBE\xD0\xB2\xD0\xBA\xD0\xBE\xD1\x82\xD0\xBE\xD1\x80\xD0\xBE\xD0\xB5\xD0\xBD\xD0\xB5\xD0\xBF\xD0\xBE\xD0\xBC\xD0\xB5\xD1\x89\xD0\xB0\xD0\xB5\xD1\x82\xD1\x81\xD1\x8F \xD0\xBF\xD0\xB5\xD1\x80\xD0\xB5\xD0\xBD\xD0\xBE\xD1\x81\xD0\xB8\xD1\x82\xD1\x81\xD1\x8F \xD0\xBF\xD0\xBE \xD1\x87\xD0\xB0\xD1\x81\xD1\x82\xD1\x8F\xD0\xBC", 3);
     }},
    {"wrap_edges", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::textWrapped(r, t, 100, "   leading spaces and  double  spaces between the words of this line of text", 2);
       ui::textWrapped(r, t, 200, "\xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7 \xE0\xB8\x9B\xE0\xB8\xB4\xE0\xB9\x88\xE0\xB8\x99 \xE0\xB8\x81\xE0\xB8\xB8\xE0\xB9\x89\xE0\xB8\x87 \xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7 \xE0\xB8\x9B\xE0\xB8\xB4\xE0\xB9\x88\xE0\xB8\x99 \xE0\xB8\x81\xE0\xB8\xB8\xE0\xB9\x89\xE0\xB8\x87 \xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7 \xE0\xB8\x9B\xE0\xB8\xB4\xE0\xB9\x88\xE0\xB8\x99 \xE0\xB8\x81\xE0\xB8\xB8\xE0\xB9\x89\xE0\xB8\x87 \xE0\xB8\xA0\xE0\xB8\xB2\xE0\xB8\xA9\xE0\xB8\xB2\xE0\xB9\x84\xE0\xB8\x97\xE0\xB8\xA2 \xE0\xB9\x80\xE0\xB8\x81\xE0\xB8\xB5\xE0\xB9\x88\xE0\xB8\xA2\xE0\xB8\xA7", 2);
       ui::textWrapped(r, t, 300, "Laying out a book takes a while: supercalifragilisticexpialidociousextraordinarilylongwordthatneverends and then the rest of the sentence goes on for quite a few more words than fit", 1);
       ui::textWrapped(r, t, 350, "word", 0);
       ui::textWrapped(r, t, 400, "bad \xE2\x82 utf8 \xFF in a line long enough to wrap onto the next line of text", 2);
     }},
    {"message", false, [](GfxRenderer& r, const Theme& t) { ui::centeredMessage(r, t, t.uiFontId, "Applying settings: the book is laid out again, which can take a minute in a long book"); }},
    {"dialog", false, [](GfxRenderer& r, const Theme& t) { ui::dialog(r, t, "Delete book?", "Remove it?", 0); }},
    {"dialog_long", false, [](GfxRenderer& r, const Theme& t) { ui::dialog(r, t, "Delete book?", "The book and its page cache will be removed from the card, and this cannot be undone at all", 1); }},
    {"dialog_dark", true, [](GfxRenderer& r, const Theme& t) { ui::dialog(r, t, "Delete book?", "Remove it?", 1); }},
    {"buttons", false, [](GfxRenderer& r, const Theme& t) { ui::buttonBar(r, t, "Back", "Open", "Up", "Down"); }},
    {"buttons_lrbc", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::setFrontButtonLayout(1);
       ui::buttonBar(r, t, "Back", "", "Previous page of the book", "Down");
       ui::setFrontButtonLayout(0);
     }},
    {"landscape_buttons", false, [](GfxRenderer& r, const Theme& t) { ui::buttonBar(r, t, "Back", "Open", "", "Down"); }},
    {"popup", false,
     [](GfxRenderer& r, const Theme& t) {
       const char* items[] = {"Name", "Date", "A size label"};
       ui::popupMenu(r, t, "Sort", items, 3, 1);
     }},
    {"popup_over", false,
     [](GfxRenderer& r, const Theme& t) {
       r.fillRect(0, 0, r.getScreenWidth(), r.getScreenHeight(), true);
       const char* items[] = {"Name", "Date", "A size label"};
       ui::popupMenu(r, t, "Sort", items, 3, 1);
     }},
    {"dialog_over", false,
     [](GfxRenderer& r, const Theme& t) {
       r.fillRect(0, 0, r.getScreenWidth(), r.getScreenHeight(), true);
       ui::dialog(r, t, "Delete book?", "The book and its page cache will be removed from the card, and this cannot be undone at all", 0);
     }},
    {"landscape_popup_over", false,
     [](GfxRenderer& r, const Theme& t) {
       r.fillRect(0, 0, r.getScreenWidth(), r.getScreenHeight(), true);
       const char* items[] = {"One", "Two"};
       ui::popupMenu(r, t, "Menu", items, 2, 0);
     }},
    {"home", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::HomeView view;
       view.setBook("The Secret Garden", "Frances Hodgson Burnett", "/Books/The Secret Garden.epub");
       view.setBattery(87);
       ui::render(r, t, view);
     }},
    {"home_empty", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::HomeView view;
       view.setBattery(87);
       ui::render(r, t, view);
     }},
    {"home_files", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::HomeView view;
       view.showRecents = false;
       view.setBattery(5);
       ui::render(r, t, view);
     }},
    {"home_long", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::HomeView view;
       view.setBook("The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card", "Somebody With A Very Long Name Indeed, And Another Coauthor", "/b.epub");
       view.setBattery(42);
       ui::render(r, t, view);
       ui::renderBatteryOnly(r, t, view);
     }},
    {"home_no_author", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::HomeView view;
       view.setBook("The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card", "", "/b.epub");
       ui::render(r, t, view);
     }},
    {"keyboard", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::KeyboardView v;
       v.setTitle("Enter Password");
       v.setPassword(true);
       for (const char c : std::string("booklover")) v.appendChar(c);
       v.keyboard.cursorY = 1;
       v.keyboard.cursorX = 0;
       ui::render(r, t, v);
     }},
    {"keyboard_text", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::KeyboardView v;
       v.setTitle("Server address");
       v.setPassword(false);
       for (const char c : std::string("https://example.org/a/very/long/path/that/must/scroll/left?x=1&y=2")) v.appendChar(c);
       v.keyboard.cursorY = 0;
       v.keyboard.cursorX = 4;
       ui::render(r, t, v);
     }},
    {"keyboard_dark", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::KeyboardView v;
       v.setTitle("Name");
       v.setPassword(false);
       for (const char c : std::string("")) v.appendChar(c);
       v.keyboard.cursorY = 0;
       v.keyboard.cursorX = 1;
       ui::render(r, t, v);
     }},
    {"keyboard_confirm", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::KeyboardView v;
       v.setTitle("A title that is far too long to fit within forty seven bytes");
       v.setPassword(false);
       for (const char c : std::string("x")) v.appendChar(c);
       v.keyboard.cursorY = 0;
       v.keyboard.cursorX = 8;
       ui::render(r, t, v);
     }},
    {"keyboard_last", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::KeyboardView v;
       v.setTitle("Symbols");
       v.setPassword(false);
       for (const char c : std::string("\\\"'<>")) v.appendChar(c);
       v.keyboard.cursorY = 9;
       v.keyboard.cursorX = 9;
       ui::render(r, t, v);
     }},
    {"game2048", false,
     [](GfxRenderer& r, const Theme& t) {
       papyrix::game2048::Game g{{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 17}, 123456, false};
       ui::renderGame2048(r, t, g, false);
     }},
    {"game2048_touch", false,
     [](GfxRenderer& r, const Theme& t) {
       papyrix::game2048::Game g{{0, 1, 0, 1, 2, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 16}, 4, false};
       ui::renderGame2048(r, t, g, true);
     }},
    {"game2048_dark", true,
     [](GfxRenderer& r, const Theme& t) {
       papyrix::game2048::Game g{{6, 5, 0, 0, 0, 7, 0, 0, 0, 0, 11, 0, 1, 0, 0, 0}, 9000, true};
       ui::renderGame2048(r, t, g, false);
     }},
    // drawQRCode of the web server screen: centred at y = 80 as in render(WebServerView).
    {"qr_url", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::drawQRCode(r, (480 - QR_BOX) / 2 + ui::QR_PADDING, 80 + ui::QR_PADDING, "http://192.168.4.1/", t.primaryTextBlack);
     }},
    {"qr_wifi", true,
     [](GfxRenderer& r, const Theme& t) {
       ui::drawQRCode(r, (480 - QR_BOX) / 2 + ui::QR_PADDING, 80 + ui::QR_PADDING, "WIFI:S:Paperust;;", t.primaryTextBlack);
     }},
    // The numeric, alphanumeric and byte modes of the QRCode library.
    {"qr_modes", false,
     [](GfxRenderer& r, const Theme& t) {
       ui::drawQRCode(r, 10 + ui::QR_PADDING, 10 + ui::QR_PADDING, "0123456789", t.primaryTextBlack);
       ui::drawQRCode(r, 260 + ui::QR_PADDING, 290 + ui::QR_PADDING, "HTTP://10.0.0.2/", t.primaryTextBlack);
       ui::drawQRCode(r, 10 + ui::QR_PADDING, 570 + ui::QR_PADDING, "WIFI:S:Кафе;;", t.primaryTextBlack);
     }},
    // Clock standby frames (src/apps/ClockFrame.cpp): renderFrame clears the screen itself.
    // 2026-03-07 14:05:09 UTC is a Saturday.
    {"clock", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 1772892309;
       f.batteryPercent = 87;
       r.setOrientation(GfxRenderer::Portrait);
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_12h", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 1772892309;
       f.utcOffset = -14;
       f.use24h = 0;
       f.dateFormat = 1;
       f.batteryPercent = 12;
       f.usbConnected = 1;
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_pm", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 1772892309;
       f.utcOffset = 3;
       f.use24h = 0;
       f.dateFormat = 2;
       f.usbConnected = 1;
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_midnight", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 1772841600 - 3 * 3600;
       f.utcOffset = 3;
       f.use24h = 0;
       f.dateFormat = 3;
       f.batteryPercent = 100;
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_dotted", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 4102444799;
       f.utcOffset = 14;
       f.dateFormat = 3;
       f.batteryPercent = 50;
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_dark", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 1772892309;
       f.appearance.invertedMode = 1;
       f.appearance.backgroundColor = 0x00;
       f.appearance.primaryTextBlack = 0;
       f.appearance.secondaryTextBlack = 0;
       f.appearance.selectionFillBlack = 0;
       f.appearance.selectionTextBlack = 1;
       f.batteryPercent = 40;
       papyrix::clock_app::renderFrame(r, f);
     }},
    {"clock_unsynced", false,
     [](GfxRenderer& r, const Theme&) {
       papyrix::clock_app::ClockFrame f;
       f.utcSeconds = 946684799;
       papyrix::clock_app::renderFrame(r, f);
     }},
};

}  // namespace

int main(int argc, char** argv) {
  if (argc != 2) {
    std::fprintf(stderr, "usage: ui_oracle DIR\n");
    return 2;
  }
  papyrix::hal::Display display;
  GfxRenderer renderer(display);
  renderer.begin();
  screens::initializeFonts(renderer);
  for (const auto& scene : SCENES) {
    const bool landscape = std::strncmp(scene.name, "landscape", 9) == 0;
    renderer.setOrientation(landscape ? GfxRenderer::LandscapeClockwise : GfxRenderer::Portrait);
    const Theme theme = scene.dark ? getBuiltinDarkTheme() : getBuiltinLightTheme();
    renderer.clearScreen(theme.backgroundColor);
    scene.draw(renderer, theme);
    if (!writePbm(std::string(argv[1]) + "/" + scene.name + ".pbm", display)) return 1;
    std::printf("%s\n", scene.name);
  }
  return 0;
}
