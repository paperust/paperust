// Reference output of the C++ text helpers.
//
//   text_oracle nfc CASES    normalise every line of CASES with utf8NormalizeNfc, print the result as hex
#include <cstdio>
#include <fstream>
#include <string>

#include "Utf8Nfc.h"

int main(int argc, char** argv) {
  if (argc != 3 || std::string(argv[1]) != "nfc") return 2;
  std::ifstream input(argv[2], std::ios::binary);
  for (std::string line; std::getline(input, line);) {
    line.resize(utf8NormalizeNfc(&line[0], line.size()));
    for (const unsigned char byte : line) std::printf("%02x", byte);
    std::printf("\n");
  }
  return 0;
}
