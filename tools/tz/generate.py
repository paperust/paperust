#!/usr/bin/env python3
"""Generates the time zone table of the settings from a pinned tzdata release.

usage: tools/tz/generate.py [--tzdata DIR]

Downloads tzdata VERSION from IANA with curl (checked against its SHA-256), compiles it with `zic -b slim` and
writes, for every zone of `zone.tab` (one or more per country, Antarctica left out) and the
fixed zones of `Etc` (UTC and Etc/GMT-14 to Etc/GMT+12), its POSIX TZ rule: the footer of the
compiled file, which gives the offsets and the daylight saving time of the zone from its last
listed change on. A zone whose changes since START are listed (a country that has just moved
to a new rule, or will) keeps them as well, each as the fixed rule of its offset until the
next one: the rule of a moment is the one of the last change before it, then the footer.

  crates/paperust-app/src/time_zone/table.rs     the table, sorted by region and city
  crates/paperust-app/testdata/time_zones.txt    offsets that Python's zoneinfo computes from
                                                 the same compiled files, for the tests of the
                                                 evaluator of the rules

`--tzdata DIR` takes the source files from DIR instead of the download (an extracted release).
The tzdata is in the public domain.
"""

import argparse
import datetime
import hashlib
import os
import subprocess
import struct
import sys
import tarfile
import tempfile
import zoneinfo

VERSION = "2026f"
SHA256 = "01b4a91cec5167ed48c11e8ab78f2048cead78ce94b0cafcad0ae8c5a3044d3d"
URL = f"https://data.iana.org/time-zones/releases/tzdata{VERSION}.tar.gz"
SOURCES = ["africa", "antarctica", "asia", "australasia", "europe", "northamerica", "southamerica",
           "etcetera", "backward"]

# Changes before this moment (2026-01-01 00:00 UTC) are left out: the clock of the device is
# later. The rule in force at it comes first in the list of a zone with later changes.
START = 1_767_225_600

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TABLE = os.path.join(REPO, "crates/paperust-app/src/time_zone/table.rs")
SAMPLES = os.path.join(REPO, "crates/paperust-app/testdata/time_zones.txt")

# The regions of the picker, in its order, and the areas of tzdata in each.
REGIONS = [
    ("Europe", ["Europe", "Arctic"]),
    ("Asia", ["Asia"]),
    ("America", ["America"]),
    ("Africa", ["Africa"]),
    ("AustraliaPacific", ["Australia", "Pacific"]),
    ("AtlanticIndian", ["Atlantic", "Indian"]),
    ("Etc", ["Etc"]),
]


def fetch(directory):
    archive = os.path.join(directory, "tzdata.tar.gz")
    subprocess.run(["curl", "-fsSL", "-o", archive, URL], check=True)
    digest = hashlib.sha256(open(archive, "rb").read()).hexdigest()
    if digest != SHA256:
        sys.exit(f"{URL}: SHA-256 {digest}, expected {SHA256}")
    source = os.path.join(directory, "src")
    os.makedirs(source)
    with tarfile.open(archive) as tar:
        tar.extractall(source, filter="data")
    return source


def read_tzif(path):
    """The footer (the POSIX TZ rule) and the changes (UTC seconds, seconds east of UTC, the
    abbreviation) of a compiled zone of TZif version 2 or later, from its 64-bit data."""
    data = open(path, "rb").read()
    if not data.startswith(b"TZif") or data[4:5] < b"2":
        sys.exit(f"{path}: not TZif version 2 or later")

    def counts(at):
        return struct.unpack(">6l", data[at + 20:at + 44])

    isut, isstd, leap, time, types, chars = counts(0)
    second = 44 + time * 5 + types * 6 + chars + leap * 8 + isstd + isut
    if data[second:second + 4] != b"TZif":
        sys.exit(f"{path}: no second header")
    isut, isstd, leap, time, types, chars = counts(second)
    at = second + 44
    times = struct.unpack(f">{time}q", data[at:at + time * 8])
    at += time * 8
    indices = data[at:at + time]
    at += time
    kinds = [struct.unpack(">lBB", data[at + 6 * i:at + 6 * i + 6]) for i in range(types)]
    at += types * 6
    names = data[at:at + chars]
    at += chars + leap * 12 + isstd + isut
    rule = data[at:].strip(b"\n").decode("ascii")
    if not rule:
        sys.exit(f"{path}: no footer")

    def kind(index):
        offset, _, name = kinds[index]
        return offset, names[name:names.index(b"\0", name)].decode("ascii")

    changes = [(moment, *kind(index)) for moment, index in zip(times, indices)]
    first = kind(0)
    return rule, changes, first


def fixed_rule(offset, name):
    """The POSIX TZ rule of a fixed offset east of UTC and its abbreviation."""
    sign = "-" if offset > 0 else ""
    hours, rest = divmod(abs(offset), 3600)
    minutes, seconds = divmod(rest, 60)
    text = f"{sign}{hours}" + (f":{minutes:02}" if minutes or seconds else "") + (f":{seconds:02}" if seconds else "")
    quoted = name if name.isalpha() and len(name) >= 3 else f"<{name}>"
    return quoted + text


def zone_rules(path):
    """The footer of a zone and its changes from START: (UTC seconds, rule), the first the rule
    in force at START. Empty when the footer holds from START on."""
    rule, changes, first = read_tzif(path)
    later = [change for change in changes if change[0] > START]
    if not later:
        return rule, []
    before = [change for change in changes if change[0] <= START]
    offset, name = (before[-1][1], before[-1][2]) if before else first
    listed = [(START, fixed_rule(offset, name))]
    # The last change starts the footer: it is the moment the list ends.
    listed += [(moment, fixed_rule(offset, name)) for moment, offset, name in later[:-1]]
    listed.append((later[-1][0], rule))
    return rule, listed


def region_of(name):
    area = name.split("/", 1)[0]
    for index, (_, areas) in enumerate(REGIONS):
        if area in areas:
            return index
    return None


def city_key(name):
    """How a zone sorts in its region: by its city, the fixed zones by their offset east."""
    if name.startswith("Etc/GMT"):
        return (-int(name[len("Etc/GMT"):] or 0), "")
    if name.startswith("Etc/"):
        return (0, "")
    return (0, name.split("/", 1)[1].replace("_", " ").casefold())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--tzdata")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="paperust-tz-") as tmp:
        source = args.tzdata or fetch(tmp)
        version = open(os.path.join(source, "version")).read().strip()
        if version != VERSION:
            sys.exit(f"{source}: tzdata {version}, expected {VERSION}")
        compiled = os.path.join(tmp, "zoneinfo")
        subprocess.run(["zic", "-b", "slim", "-d", compiled] + [os.path.join(source, name) for name in SOURCES], check=True)
        names = []
        for line in open(os.path.join(source, "zone.tab"), encoding="utf-8"):
            if line.startswith("#") or not line.strip():
                continue
            name = line.split("\t")[2].strip()
            if region_of(name) is not None:
                names.append(name)
        names.append("Etc/UTC")
        names += [f"Etc/GMT{offset:+d}" if offset else "Etc/GMT" for offset in range(-14, 13) if offset]
        zones = sorted(set(names), key=lambda name: (region_of(name), city_key(name)))
        compiled_rules = {name: zone_rules(os.path.join(compiled, name)) for name in zones}
        rules = sorted({rule for footer, listed in compiled_rules.values() for rule in [footer] + [r for _, r in listed]})
        changes = []
        table = []
        for name in zones:
            footer, listed = compiled_rules[name]
            table.append((name, region_of(name), rules.index(footer), len(changes), len(listed)))
            changes += [(moment, rules.index(rule)) for moment, rule in listed]

        os.makedirs(os.path.dirname(TABLE), exist_ok=True)
        with open(TABLE, "w") as out:
            out.write(f"// Generated by tools/tz/generate.py from tzdata {VERSION}; do not edit.\n\n")
            out.write("use super::Region;\n\n")
            out.write("/// Every POSIX TZ rule of the zones, once each.\n")
            out.write(f"pub(super) static RULES: [&str; {len(rules)}] = [\n")
            for rule in rules:
                out.write(f'    "{rule}",\n')
            out.write("];\n\n")
            out.write("/// Every zone, by region and city: its name, its region, its rule (the footer of tzdata) and\n")
            out.write("/// the first and the number of its changes in `CHANGES`.\n")
            out.write(f"pub(super) static ZONES: [(&str, Region, u16, u16, u8); {len(table)}] = [\n")
            for name, region, rule, first, count in table:
                out.write(f'    ("{name}", Region::{REGIONS[region][0]}, {rule}, {first}, {count}),\n')
            out.write("];\n\n")
            out.write(f"/// The changes of the zones from {START} (2026-01-01 UTC): from when (UTC seconds) a rule is\n")
            out.write("/// in force, until the next change of the zone; its rule stays from its last change on.\n")
            out.write(f"pub(super) static CHANGES: [(i64, u16); {len(changes)}] = [\n")
            for moment, rule in changes:
                out.write(f"    ({moment}, {rule}),\n")
            out.write("];\n")

        # Offsets of every zone at instants around this year's and next year's changes.
        instants = []
        for year in (2026, 2027, 2031):
            for month in range(1, 13):
                for day in (1, 15, 28):
                    instants.append(int(datetime.datetime(year, month, day, 12, tzinfo=datetime.timezone.utc).timestamp()))
        with open(SAMPLES, "w") as out:
            out.write(f"# Generated by tools/tz/generate.py from tzdata {VERSION}: a zone and the seconds east of\n")
            out.write("# UTC that Python's zoneinfo gives at each instant of the first line, from the compiled files.\n")
            out.write("instants " + " ".join(map(str, instants)) + "\n")
            for name in zones:
                with open(os.path.join(compiled, name), "rb") as f:
                    zone = zoneinfo.ZoneInfo.from_file(f, key=name)
                offsets = []
                for instant in instants:
                    moment = datetime.datetime.fromtimestamp(instant, tz=datetime.timezone.utc).astimezone(zone)
                    offsets.append(str(int(moment.utcoffset().total_seconds())))
                out.write(name + " " + " ".join(offsets) + "\n")
        print(f"{len(table)} zones, {len(rules)} rules: {TABLE}")


if __name__ == "__main__":
    main()
