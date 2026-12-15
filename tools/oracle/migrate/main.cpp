// Files of the C++ firmware's /.papyrix folder, written by its own serialization code, for
// the tests of paperust-migrate (testdata/golden/migrate/<case>/.papyrix/...).
//
//   migrate_oracle DIR    write every case under DIR
//
// Built against the mocks of the C++ unit tests (test/mocks, test/common), as its store tests.
#include <cstdio>
#include <cstring>
#include <memory>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "RecentBooksStore.h"
#include "PapyrixSettings.h"
#include "ReadingStatsStore.h"
#include "Serialization.h"
#include "SettingsSerialization.h"
#include "apps/ClockSettings.h"
#include "apps/Game2048Store.h"
#include "game2048_storage.h"

namespace {

bool write(const std::filesystem::path& path, const void* data, size_t size) {
  std::filesystem::create_directories(path.parent_path());
  std::ofstream file(path, std::ios::binary);
  file.write(static_cast<const char*>(data), static_cast<std::streamsize>(size));
  return static_cast<bool>(file);
}

bool write(const std::filesystem::path& path, const std::vector<uint8_t>& data) {
  return write(path, data.data(), data.size());
}

// The bytes `write` puts into an in-memory file of the test mocks.
template <typename Write>
std::string written(Write write) {
  auto buffer = std::make_shared<std::string>();
  FsFile file;
  file.setSharedBuffer(buffer);
  write(file);
  file.close();
  return *buffer;
}

}  // namespace

int main(int argc, char** argv) {
  if (argc != 2) {
    std::fprintf(stderr, "usage: migrate_oracle DIR\n");
    return 2;
  }
  const std::filesystem::path out = argv[1];
  const auto papyrix = out / "card" / ".papyrix";
  bool ok = true;

  // Recent books, newest first: a book in a folder, one at the root, one with a Cyrillic name.
  std::vector<papyrix::RecentBook> recent = {
      {"/books/Lorem.epub", "Lorem's Ipsum Dolor Sit Amet", "Consectetur Adipiscing"},
      {"/notes.md", "notes", ""},
      {"/books/Лорем 2.fb2", "Лорем 2", "Ипсум"},
  };
  ok &= write(papyrix / "recent.bin", papyrix::RecentBooksStore::serializeList(recent));

  // Reading statistics, as sessions add them.
  std::vector<papyrix::ReadingStatsRecord> stats;
  papyrix::ReadingStatsStore::applySession(stats, "/books/Lorem.epub", 3725, true, 42);
  papyrix::ReadingStatsStore::applySession(stats, "/books/Lorem.epub", 60, true, 47);
  papyrix::ReadingStatsStore::applySession(stats, "/notes.md", 15, false, 0);
  ok &= write(papyrix / "reading-stats.bin", papyrix::ReadingStatsStore::serializeRecords(stats));

  // A 2048 game in progress, through the store's own save.
  papyrix::hal::Storage storage;
  game2048_test::reset();
  papyrix::game2048::Game game{{1, 2, 0, 3, 0, 0, 11, 0, 0, 0, 0, 0, 4, 0, 0, 1}, 2148, true};
  ok &= papyrix::game2048::save(storage, game);
  const auto record = game2048_test::files.find(game2048_test::finalPath);
  ok &= record != game2048_test::files.end() &&
        write(papyrix / "apps" / "2048.bin", record->second->data(), record->second->size());

  // Settings of the clock app, through its own encoder (`saveSettings` writes them as they are).
  papyrix::clock_app::ClockSettings clock;
  clock.utcOffset = 3;
  clock.use24h = false;
  clock.dateFormat = 3;
  clock.ntpSyncSetting = 1;
  clock.face = papyrix::clock_faces::Face::Retro;
  clock.powerMode = papyrix::clock_app::PowerMode::PowerSaving;
  char clockText[320];
  const size_t clockSize = papyrix::clock_app::encodeSettings(clock, clockText, sizeof(clockText));
  ok &= clockSize > 0 && write(papyrix / "apps" / "clock.txt", clockText, clockSize);

  // Settings as the current firmware writes them (version 19), changed from the defaults.
  papyrix::Settings settings;
  settings.sleepScreen = papyrix::Settings::SleepCover;
  settings.textLayout = papyrix::Settings::LayoutLarge;
  settings.orientation = papyrix::Settings::LandscapeCCW;
  settings.fontSize = papyrix::Settings::FontLarge;
  settings.paragraphAlignment = papyrix::Settings::AlignLeft;
  settings.hyphenation = 0;
  settings.textAntiAliasing = 1;
  settings.lineSpacing = papyrix::Settings::SpacingRelaxed;
  settings.autoSleepMinutes = papyrix::Settings::Sleep30Min;
  settings.frontLightTimeout = 3;
  settings.smoothFrontLight = 1;
  std::strncpy(settings.lastBookPath, "/books/Lorem.epub", sizeof(settings.lastBookPath));
  std::strncpy(settings.fileListDir, "/books", sizeof(settings.fileListDir));
  const auto current = written([&](FsFile& file) { papyrix::writeSettingsFile(file, settings); });
  ok &= write(papyrix / "settings.bin", current.data(), current.size());

  // An old file (version 7): sixteen fields, before the font sizes moved up by one.
  const auto old = written([&](FsFile& file) {
    serialization::writePod(file, papyrix::kSettingsMagic);
    serialization::writePod(file, uint8_t{7});
    serialization::writePod(file, uint8_t{16});
    const uint8_t fields[16] = {papyrix::Settings::SleepDark, papyrix::Settings::LayoutCompact, 0, 1, 0,
                                papyrix::Settings::FontSmall, 5, 0, 1, papyrix::Settings::AlignCenter, 1, 0, 1, 0, 0,
                                papyrix::Settings::SpacingCompact};
    for (const auto field : fields) serialization::writePod(file, field);
  });
  ok &= write(out / "old-settings" / ".papyrix" / "settings.bin", old.data(), old.size());

  std::printf("%s\n", ok ? "written" : "FAILED");
  return ok ? 0 : 1;
}
