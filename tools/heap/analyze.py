# Peak heap of the application from massif files (useful bytes). Each allocation belongs to the
# first frame, going out from the allocator, that is not the standard library: the reader's
# crates count, the simulator's own code (frames as PGM, its copy of the shown frame and of the
# gray planes, its second renderer) and the test harness and fake peers of the network tests do
# not. Allocations with no such frame (thread start, runtime) count.
#
# Massif records the exact peak of the whole process; the app's peak reported here is the
# largest app share among the snapshots (1000 of them), so it is sampled. Compare runs of the
# same tool only, `main` measured again beside a change, and do not cite an out/heap/heap.txt
# left by an older run.
import re, sys

def category(what):
    label = re.sub(r"^0x[0-9A-F]+: ", "", what).lstrip("<")
    if re.match(r"(alloc|core|std|hashbrown)::", label) or label.startswith(("malloc", "realloc", "calloc", "operator new", "(heap allocation")):
        return None
    # A frame buffer is the app's or the simulator's by who makes it: the board's (made with the
    # board's parts, as the firmware's board makes it) counts, the simulator's copies of the
    # shown frame do not.
    if label.startswith("paperust_platform::framebuffer::Framebuffer>::new"):
        return None
    if label.startswith("paperust_sim::device::parts"):
        return "app"
    # The simulator's own code, and what only it asks of the reader's crates: frames as PGM.
    if label.startswith("paperust_sim::") or label.startswith(("paperust_gfx::Renderer>::to_pgm", "paperust_gfx::Canvas>::to_pgm")):
        return "sim"
    if re.match(r"(test|getopts|calibre_net|ipp_net|localsend_net|sntp_net|server|calibre|ipp|localsend)::", label):
        return "test"
    if re.match(r"paperust_\w+::", label) or re.match(r"\w+::", label):
        return "app"
    return None  # libc and unknown frames: look further out

def parse(path):
    snaps, cur = [], None
    for line in open(path):
        line = line.rstrip("\n")
        if line.startswith("snapshot="):
            cur = {"heap": 0, "nodes": []}; snaps.append(cur)
        elif line.startswith("mem_heap_B="):
            cur["heap"] = int(line.split("=")[1])
        else:
            m = re.match(r"( *)n(\d+): (\d+) (.*)", line)
            if m and cur is not None:
                cur["nodes"].append((len(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4)))
    return snaps

def split(snapshot):
    """Bytes per category, and per deciding frame of the app."""
    totals = {"app": 0, "sim": 0, "test": 0, "other": 0}
    sites = {}
    stack = []  # decided category of each ancestor, or None
    for depth, children, size, what in snapshot["nodes"]:
        if depth == 0:
            stack = [None]; continue
        stack = stack[:depth]
        decided = next((c for c in stack if c), None)
        mine = None if decided else category(what)
        if mine:
            totals[mine] += size
            if mine == "app":
                key = re.sub(r"^0x[0-9A-F]+: ", "", what)[:100]
                sites[key] = sites.get(key, 0) + size
        elif not decided and children == 0:
            totals["other"] += size
        stack.append(decided or mine)
    return totals, sites

def report(path, top):
    best = last = None
    for s in parse(path):
        if not s["nodes"]: continue
        totals, sites = split(s)
        value = totals["app"] + totals["other"]
        last = (value, totals, sites)
        if best is None or value > best[0]:
            best = last
    name = path.rsplit("/", 1)[-1]
    value, totals, sites = best
    print(f"{name:22} app {value / 1024:7.1f} KiB (other {totals['other'] / 1024:.1f}; at that moment sim {totals['sim'] / 1024:.1f}, test {totals['test'] / 1024:.1f})")
    for key, size in sorted(sites.items(), key=lambda kv: -kv[1])[:top]:
        print(f"      {size / 1024:7.1f} KiB {key}")
    # A simulator that serves its card is killed while it serves, so its last snapshot is the
    # heap held while the radio is on: the reader as the script left it, and the idle server.
    if name == "web" or name.endswith("-radio"):
        value, totals, sites = last
        print(f"{'':22} at the end {value / 1024:7.1f} KiB")
        for key, size in sorted(sites.items(), key=lambda kv: -kv[1])[:top]:
            print(f"      {size / 1024:7.1f} KiB {key}")

top = 0
args = sys.argv[1:]
if args and args[0].startswith("--top="):
    top = int(args[0].split("=")[1]); args = args[1:]
for path in args:
    report(path, top)
