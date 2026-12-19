#!/bin/sh
# Runs cargo with run.sh as the runner of the host's binaries: the tests and the simulator run
# with the FatFs lock rules of the firmware (fatlock.c).
set -e
here="$(cd "$(dirname "$0")" && pwd)"
host="$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')"
export "CARGO_TARGET_${host}_RUNNER=$here/run.sh"
exec cargo "$@"
