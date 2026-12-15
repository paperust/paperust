# The design-capacity load of the C++ BatteryMonitor on the gauge model of its unit test
# (test/unit/battery/BatteryMonitorCapacityTest.cpp), printing what it writes to the gauge, for
# the tests of paperust_platform::xteink_c3_power. Configure with -DROOT=<papyrix-reader>; the
# sources and flags are those of the test's target in test/CMakeLists.txt.
cmake_minimum_required(VERSION 3.16)
project(paperust_bq27220_oracle CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
add_compile_definitions(TEST_BUILD PAPYRIX_TARGET_XTEINK_C3=1)
include_directories(
  ${ROOT}/test/mocks
  ${ROOT}/test/common
  ${ROOT}/test/unit/battery
  ${ROOT}/src
  ${ROOT}/src/core
  ${ROOT}/lib/EInkDisplay/include
  ${ROOT}/lib/BoardSupport/include
  ${ROOT}/lib/BatteryMonitor/include
)
add_executable(bq27220_oracle
  main.cpp
  ${ROOT}/lib/BatteryMonitor/src/BatteryMonitor.cpp
  ${ROOT}/lib/BatteryMonitor/src/Cw2017Backend.cpp
  ${ROOT}/src/hal/Battery.cpp
  ${ROOT}/lib/BoardSupport/src/HardwareIdentity.cpp
  ${ROOT}/lib/BoardSupport/src/BoardProfiles.cpp
  ${ROOT}/test/common/test_utils.cpp
  ${ROOT}/test/common/test_font_data.cpp
  ${ROOT}/test/mocks/platform_stubs.cpp
  ${ROOT}/lib/BoardSupport/src/TouchTransform.cpp
)
