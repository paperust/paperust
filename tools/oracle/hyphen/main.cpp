// Reference output of the C++ hyphenation library.
//
//   hyphen_oracle tries DIR        write <lang>.trie: u32 little-endian root offset, then the trie
//   hyphen_oracle breaks WORDS     print break offsets of every word for every language
#include <cstdio>
#include <fstream>
#include <string>
#include <vector>

#include "Hyphenation.h"
#include "generated/hyph-de.trie.h"
#include "generated/hyph-en.trie.h"
#include "generated/hyph-es.trie.h"
#include "generated/hyph-fr.trie.h"
#include "generated/hyph-it.trie.h"
#include "generated/hyph-ru.trie.h"
#include "generated/hyph-uk.trie.h"

namespace {

struct Trie {
  const char* lang;
  const SerializedHyphenationPatterns* patterns;
};
const Trie TRIES[] = {{"de", &de_patterns}, {"en", &en_patterns}, {"es", &es_patterns}, {"fr", &fr_patterns},
                      {"it", &it_patterns}, {"ru", &ru_patterns}, {"uk", &uk_patterns}};

// "none" clears the language; the others include tags that need normalisation.
const char* LANGUAGES[] = {"none", "en", "ru", "de", "fr", "es", "it", "uk", "EN-us", "rus", "ger", "xx"};

}  // namespace

int main(int argc, char** argv) {
  if (argc != 3) return 2;
  const std::string command = argv[1];
  if (command == "tries") {
    for (const auto& trie : TRIES) {
      std::ofstream file(std::string(argv[2]) + "/" + trie.lang + ".trie", std::ios::binary);
      const uint32_t root = static_cast<uint32_t>(trie.patterns->rootOffset);
      const char header[4] = {static_cast<char>(root), static_cast<char>(root >> 8), static_cast<char>(root >> 16),
                              static_cast<char>(root >> 24)};
      file.write(header, 4);
      file.write(reinterpret_cast<const char*>(trie.patterns->data), static_cast<std::streamsize>(trie.patterns->size));
      std::fprintf(stderr, "%s: root %u, %zu bytes\n", trie.lang, root, trie.patterns->size);
    }
    return 0;
  }
  if (command == "breaks") {
    std::vector<std::string> words;
    std::ifstream input(argv[2]);
    for (std::string line; std::getline(input, line);) {
      if (!line.empty()) words.push_back(line);
    }
    for (const char* lang : LANGUAGES) {
      Hyphenation::setLanguage(std::string(lang) == "none" ? "" : lang);
      for (int fallback = 0; fallback < 2; ++fallback) {
        for (const auto& word : words) {
          std::printf("%s %d %s =>", lang, fallback, word.c_str());
          for (const auto& info : Hyphenation::breakOffsets(word, fallback != 0)) {
            std::printf(" %zu:%d", info.byteOffset, info.requiresInsertedHyphen ? 1 : 0);
          }
          std::printf("\n");
        }
      }
    }
    return 0;
  }
  return 2;
}
