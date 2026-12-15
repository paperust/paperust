// Prints the writes of the C++ design-capacity load to the BQ27220 model of its unit test, one
// scenario per line: the scenario's name, then the writes ("W<register>=<word>") in order. The
// test file is compiled here with its own main renamed, so its model and `run` are used as they
// are; the C++ repository is not touched.
#define main capacity_test_main
#include "BatteryMonitorCapacityTest.cpp"
#undef main

namespace {

void print(const char* name, const FakeGauge& fake) {
  std::printf("%s", name);
  for (const auto& entry : fake.log)
    if (entry[0] == 'W') std::printf(" %s", entry.c_str());
  std::printf("\n");
}

}  // namespace

int main() {
  TestUtils::TestRunner runner("bq27220_oracle");
  Wire.setDeviceHooks(&hostI2cWrite, &hostI2cRead);
  {
    FakeGauge fake;
    run(runner, fake);
    print("fresh", fake);
    fake.log.clear();
    run(runner, fake);
    print("again", fake);
  }
  for (const uint16_t dc : {uint16_t{3000}, TARGET}) {
    FakeGauge fake;
    fake.set(DM_DC, dc);
    fake.set(DM_FCC, 2744);
    fake.fcc = 2744;
    run(runner, fake);
    print(dc == TARGET ? "fcc_too_high_dc_650" : "fcc_too_high_dc_3000", fake);
  }
  {
    FakeGauge aged;
    aged.set(DM_FCC, 560);
    run(runner, aged);
    print("aged_fcc", aged);
  }
  return runner.allPassed() ? 0 : 1;
}
