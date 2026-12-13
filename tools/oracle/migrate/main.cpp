// Files of the C++ firmware's /.papyrix folder, written by its own serialization code, for
// the tests of paperust-migrate (testdata/golden/migrate/<case>/.papyrix/...).
//
//   migrate_oracle DIR    write every case under DIR
//
// Built against the mocks of the C++ unit tests (test/mocks, test/common), as its store tests.
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "RecentBooksStore.h"
#include "ReadingStatsStore.h"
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
      {"/books/Alice.epub", "Alice's Adventures in Wonderland", "Lewis Carroll"},
      {"/notes.md", "notes", ""},
      {"/books/Псионик 2.fb2", "Псионик 2", "Автор"},
  };
  ok &= write(papyrix / "recent.bin", papyrix::RecentBooksStore::serializeList(recent));

  // Reading statistics, as sessions add them.
  std::vector<papyrix::ReadingStatsRecord> stats;
  papyrix::ReadingStatsStore::applySession(stats, "/books/Alice.epub", 3725, true, 42);
  papyrix::ReadingStatsStore::applySession(stats, "/books/Alice.epub", 60, true, 47);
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

  std::printf("%s\n", ok ? "written" : "FAILED");
  return ok ? 0 : 1;
}
