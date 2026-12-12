// Reference output of the C++ text helpers.
//
//   text_oracle nfc CASES      normalise every line of CASES with utf8NormalizeNfc, print the result as hex
//   text_oracle arabic CASES   shape every line with ArabicShaper::shapeText: the code points in hex
//   text_oracle thai CASES     every line in clusters (ThaiClusterBuilder), each glyph as
//                              codepoint:xOffset:yOffset:zeroAdvance, clusters separated by " | ";
//                              then the cluster boundaries of ThaiWordBreak::nextClusterBoundary
#include <cstdio>
#include <fstream>
#include <string>

#include "ArabicShaper.h"
#include "ThaiShaper.h"
#include "Utf8Nfc.h"

int main(int argc, char** argv) {
  if (argc != 3) return 2;
  const std::string command = argv[1];
  std::ifstream input(argv[2], std::ios::binary);
  for (std::string line; std::getline(input, line);) {
    if (command == "nfc") {
      line.resize(utf8NormalizeNfc(&line[0], line.size()));
      for (const unsigned char byte : line) std::printf("%02x", byte);
    } else if (command == "arabic") {
      const char* separator = "";
      for (const uint32_t cp : ArabicShaper::shapeText(line.c_str())) {
        std::printf("%s%x", separator, cp);
        separator = " ";
      }
    } else if (command == "thai") {
      const char* separator = "";
      for (const auto& cluster : ThaiShaper::ThaiClusterBuilder::buildClusters(line.c_str())) {
        std::printf("%s", separator);
        const char* glyphSeparator = "";
        for (const auto& glyph : cluster.glyphs) {
          std::printf("%s%x:%d:%d:%d", glyphSeparator, glyph.codepoint, glyph.xOffset, glyph.yOffset,
                      glyph.zeroAdvance ? 1 : 0);
          glyphSeparator = " ";
        }
        separator = " | ";
      }
      std::printf(" #");
      for (size_t offset = 0; offset < line.size();) {
        const size_t next = ThaiShaper::ThaiWordBreak::nextClusterBoundary(line.c_str(), offset);
        std::printf(" %zu", next);
        offset = next > offset ? next : offset + 1;
      }
    } else {
      return 2;
    }
    std::printf("\n");
  }
  return 0;
}
