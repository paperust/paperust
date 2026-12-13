# The serialization of the C++ stores, on the mocks of its unit tests (test/), writing the
# files paperust-migrate reads. Configure with -DROOT=<papyrix-reader>.
cmake_minimum_required(VERSION 3.16)
project(paperust_migrate_oracle CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
add_compile_definitions(TEST_BUILD)
include_directories(
  ${ROOT}/test/mocks
  ${ROOT}/test/common
  ${ROOT}/src
  ${ROOT}/src/core
  ${ROOT}/src/content
  ${ROOT}/lib/Serialization/src
  ${ROOT}/lib/MiniApps/src
  ${ROOT}/lib/Utf8/src
  ${ROOT}/lib/FsHelpers/src
  ${ROOT}/lib/BoardSupport/include
  ${ROOT}/lib/RenderTypes/src
  ${ROOT}/lib/EpdFont/src
)
add_executable(migrate_oracle
  main.cpp
  ${ROOT}/src/content/ReadingStatsStore.cpp
  ${ROOT}/src/core/SettingsSerialization.cpp
  ${ROOT}/src/apps/Game2048.cpp
  ${ROOT}/src/apps/Game2048Store.cpp
  ${ROOT}/src/apps/ClockSettings.cpp
)
