"""Reads a macOS `sample` report of duckproof (see sample.sh), on the thread doing the work.

Usage (run with `uv run --no-project python -I`):
  tree.py REPORT inclusive N        the N functions with the most samples, their callees included
  tree.py REPORT phases             samples by the outermost kind of work they are part of
                                    (tests, function bodies checked on their own, modules run at
                                    import, the import-order check), and how many are in calls
                                    followed, joins, summaries applied and escapes
  tree.py REPORT children NAME      what NAME spends its samples in, one frame below it
  tree.py REPORT callers NAME N     the N frames above NAME, by samples

Names are Rust's mangled symbols, decoded roughly (`heap::Heap::merge`); match them as printed.
"""
import re
import sys
from collections import Counter, defaultdict

LINE = re.compile(r"^([ +!:|]*?)(\d+) (.*)$")


def demangle(name):
    name = re.sub(r"\s+\(in [^)]*\)", "", name)
    name = re.sub(r"\s+\+ \d+.*$", "", name)
    name = re.sub(r"\s+\[0x[0-9a-f]+\].*$", "", name)
    name = re.sub(r"\s+[\w./-]+\.rs:\d+$", "", name)
    # Rust v0 mangling, roughly: the identifiers, each written as its length and then itself.
    if name.startswith("_R"):
        parts, i = [], 0
        while i < len(name):
            if name[i].isdigit() and not name[i - 1].isdigit():
                j = i
                while j < len(name) and name[j].isdigit():
                    j += 1
                n = int(name[i:j])
                if j < len(name) and name[j] == "_":
                    j += 1
                ident = name[j:j + n]
                if n and len(ident) == n and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", ident):
                    parts.append(ident)
                    i = j + n
                    continue
            i += 1
        skip = {"core", "std", "alloc", "tycheck", "hir", "duckproof", "infer"}
        parts = [p for p in parts if p not in skip]
        name = "::".join(parts[-3:]) if parts else name
    return name.strip()


def threads(path):
    lines = open(path).read().split("Call graph:")[1].split("Total number in stack")[0].splitlines()
    out, current = [], None
    for line in lines:
        m = LINE.match(line)
        if not m:
            continue
        depth = len(m.group(1))
        if depth <= 4 and "Thread_" in m.group(3):
            current = []
            out.append((int(m.group(2)), current))
        if current is not None:
            current.append((depth, int(m.group(2)), demangle(m.group(3))))
    return out


def self_stacks(nodes):
    """(stack, self samples) for each node."""
    stack, result = [], []
    children = defaultdict(int)
    for i, (depth, count, name) in enumerate(nodes):
        while stack and stack[-1][0] >= depth:
            d, c, n, idx = stack.pop()
        if stack:
            children[stack[-1][3]] += count
        stack.append((depth, count, name, i))
        result.append([s[2] for s in stack])
    return [(result[i], nodes[i][1] - children[i]) for i in range(len(nodes))]


def main():
    path, mode = sys.argv[1], sys.argv[2]
    # The thread doing the work: not the main one, which waits for it.
    total, nodes = max((t for t in threads(path) if "main-thread" not in t[1][0][2]
                        and "Main Thread" not in t[1][0][2]), key=lambda t: t[0])
    stacks = self_stacks(nodes)
    if mode == "inclusive":
        inc = Counter()
        for stack, own in stacks:
            for name in set(stack):
                inc[name] += own
        for name, c in inc.most_common(int(sys.argv[3])):
            print(f"{c:6d} {100*c/total:5.1f}%  {name}")
    elif mode == "callers":
        target, n = sys.argv[3], int(sys.argv[4])
        callers = Counter()
        for stack, own in stacks:
            for i, name in enumerate(stack):
                if target in name:
                    path_ = " <- ".join(reversed(stack[max(0, i - n):i + 1]))
                    callers[path_] += own
                    break
        for p, c in callers.most_common(15):
            print(f"{c:6d}  {p}")
    elif mode == "phases":
        # Each sample by the outermost kind of work it is part of, and within that, whether it
        # is in a call being followed, a summary applied, or joining states.
        phases, kinds = Counter(), Counter()
        for stack, own in stacks:
            joined = " ".join(stack)
            if "run_method" in joined:
                phase = "unittest tests"
            elif "infer_function_def" in joined:
                phase = "function bodies checked on their own"
            elif "check_load_order" in joined or "Replay::import" in joined:
                phase = "import-order check"
            elif "run_module" in joined:
                phase = "modules run at import"
            else:
                phase = "other (parsing, setup)"
            phases[phase] += own
            for kind, marker in [("joining states (merge)", "merge_as"),
                                 ("summaries applied", "apply_summary"),
                                 ("handed to unseen code (escape)", "escape_for_reason_given"),
                                 ("calls followed", "eval_body")]:
                if marker in joined:
                    kinds[kind] += own
        for name, c in phases.most_common():
            print(f"{c:6d} {100*c/total:5.1f}%  {name}")
        print("-- overlapping:")
        for name, c in kinds.most_common():
            print(f"{c:6d} {100*c/total:5.1f}%  {name}")
    elif mode == "children":
        # What `target` spends its time in: the frame below its outermost occurrence, and
        # itself.
        target = sys.argv[3]
        below = Counter()
        for stack, own in stacks:
            idx = next((i for i, name in enumerate(stack) if name == target), None)
            if idx is None:
                continue
            below[stack[idx + 1] if idx + 1 < len(stack) else "(self)"] += own
        whole = sum(below.values())
        for name, c in below.most_common(20):
            print(f"{c:6d} {100*c/whole:5.1f}%  {name}")
    print(f"total {total}")


main()
