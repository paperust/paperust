# Golden trace

A differential test of the whole firmware in the simulator: `golden.py` runs 1065 scripts
(hand-written walks through every screen, chapter jumps, font and margin changes in the middle
of a book, restarts in the middle of a layout, the time synced from the settings of an open
book, notes opened from the book menu and by a tap, and seeded random walks with touch, sleep and power) on fresh cards of generated and test
books, on the X4 Pro, X4 and X3 profiles in five settings. For every frame it records the
status line and a hash of the image. Two builds that show the same screens give the same trace,
so comparing the trace of a change with the trace of `main` finds every screen the change
alters. The differences a change means to make are then explained one by one.

Nothing here is committed but the scripts: simulators, sources and traces go to `out/golden/`,
which git ignores.

## Use

Inside `nix develop`, from the repository root:

```sh
tools/golden/build-sim.sh a174f54     # once: the firmware before the positions (below)
tools/golden/baseline.sh 1366c99      # the baseline of a commit of main: two runs of its trace
tools/golden/check.sh 1366c99         # this checkout against it
```

- `build-sim.sh COMMIT` builds the simulator of a commit into `out/golden/sim-COMMIT`. Its
  sources go to `out/golden/COMMIT/`: this repository in `paperust/`, taken with `git archive`,
  and beside it every library as it was on its `main` branch at the time of the commit, taken
  from the sibling checkouts (`PAPERUST_SIBLINGS`, found as the justfile finds it), with the
  Cargo configuration of `tools/siblings`. A directory that is there already is used as it is,
  so a library can be put in place by hand.
- `baseline.sh COMMIT` builds the simulator if it is missing and runs the trace twice, into
  `out/golden/base-COMMIT-1.txt` and `-2.txt`. The two differ where a screen shows something
  random (the access code of the web server); those lines are not compared.
- `check.sh COMMIT` builds the simulator of the checkout, runs the trace into
  `out/golden/head.txt` and compares it with the baseline: `compare.py` prints the first line
  that differs in each case that differs (for a case with more or fewer lines, its frames
  before and after), and the count. It exits with 1 when any case differs.
- `golden.py SIM OUT [--only N]` runs the trace of one simulator, or of its first N cases.
  The simulator runs with the file locking of FatFs (`tools/fatlock`): a refusal shows in its
  frames or in the stderr the trace records. `PAPERUST_FATLOCK=0` turns it off.

The migration cases (D5) start from a card that the firmware before the positions left: they
run the scripts of their `pre=` first with `out/golden/sim-a174f54` (or `GOLDEN_PRE_SIM`), then
the simulator under test. A run takes about 20 minutes; the two runs of a baseline go in
parallel.

To read a difference, run its case alone with the simulator's `--out` and look at the frames:
the case line gives the board, the settings, the card (`card=`) and the script.
