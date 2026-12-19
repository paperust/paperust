#!/usr/bin/env python3
"""compare.py BASE1 BASE2 NEW: differences of NEW from BASE1, ignoring lines where the two
baseline runs differ (random access codes)."""

import sys


def cases(path):
    out, cur = {}, None
    for line in open(path):
        if line.startswith("## case"):
            cur = line
            out[cur] = []
        else:
            out[cur].append(line)
    return out


b1, b2, new = (cases(p) for p in sys.argv[1:4])
bad = 0
for key, lines in b1.items():
    other = b2[key]
    got = new.get(key)
    if got is None:
        print("missing case", key.strip())
        bad += 1
        continue
    if len(got) != len(lines):
        frames = [sum(line.startswith("frame ") for line in trace) for trace in (lines, got)]
        print("DIFF (length)", key.strip()[:120], f"frames {frames[0]} -> {frames[1]} ({frames[1] - frames[0]:+})")
        bad += 1
        continue
    for i, (a, b, c) in enumerate(zip(lines, other, got)):
        if a != c and a == b:
            print("DIFF", key.strip()[:120], "line", i, a.strip(), "->", c.strip())
            bad += 1
            break
print(f"{len(b1)} cases, {bad} differ")
sys.exit(1 if bad else 0)
