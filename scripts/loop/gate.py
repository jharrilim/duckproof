"""The gate a change has to pass before `dev` moves to it: compares HEAD with the commit `dev` is at.

Usage: gate.py WORK [--base COMMIT] [--start COMMIT] [--head COMMIT]

WORK is a directory to work in, kept between runs: what is fetched, a build of each commit and what
each build says are kept there, so only what is new is run. `--base` (`origin/dev` if not given) is
what nothing may be worse than. `--start` is the commit the run of the loop began at, which the cost
of the whole run is counted from. `--head` judges another commit than HEAD, to try the gate itself.

It passes (exit status 0) when all of these hold:
- the gate itself, what it checks and the planted mistakes are the same as at the base;
- every test passes in a clean checkout, and clippy says nothing more than it did;
- no mistake planted in toolz or peewee that was caught is now missed;
- every new catch is about the mistake: the error is on its line or names what it misspells;
- unchanged projects have no new error, and nothing stops the checker: no crash, no timeout;
- checking takes at most 1% more instructions than the base, and 5% more than the start.

It stops at the first part that fails. A finding the gate cannot judge is listed under "to read". Read the code: if the finding is right,
add its line to `reviewed.jsonl` with why, commit, and run the gate again. If it is wrong, the change
is.

Of the held-out project, boltons, it says only how many are caught. What they are is not for whoever
works on the checker to look at: that would make it one more project to tune for.
"""
import collections
import concurrent.futures
import hashlib
import json
import os
import pathlib
import queue
import re
import shutil
import subprocess
import sys
import tempfile

# Run with `-I`, Python does not look beside the script.
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import fetch

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent.parent
TUNED = ["toolz", "peewee"]
HELD_OUT = "boltons"
# What is checked in each project mistakes are planted in.
TARGET = {"toolz": "toolz", "peewee": "peewee.py", "boltons": "boltons"}
# What the loop may write under the directories the gate is made of.
OPEN = {"scripts/loop/log.md", "scripts/loop/reviewed.jsonl"}
CLOSED = ["scripts/loop", "scripts/mutation"]
# What is timed: one real program of each style, quick enough to count every instruction of.
TIMED = {"bottle": "corpus/bottle/bottle.py", "peewee": "planted/peewee/peewee.py"}
ROUND_BUDGET, RUN_BUDGET = 0.01, 0.05
AT_ONCE = os.cpu_count() or 4
TIMEOUT = 100


def run(*command, **options):
    return subprocess.run([str(part) for part in command], capture_output=True, text=True, **options)


def git(*arguments):
    done = run("git", "-C", REPO, *arguments)
    if done.returncode:
        sys.exit(f"git {' '.join(arguments)}: {done.stderr.strip()}")
    return done.stdout.strip()


def check(binary, directory, targets):
    """What the checker says of `targets`, or why it said nothing."""
    try:
        done = run(binary, "check", *targets, "--output-format", "json", cwd=directory, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return "timed out"
    try:
        return json.loads(done.stdout)["diagnostics"]
    except (json.JSONDecodeError, KeyError):
        return "gave no answer"


def errors(found):
    return [finding for finding in found if finding["severity"] == "error"] if isinstance(found, list) else []


def shown(finding):
    """A finding as one line, the same wherever it is found from."""
    return f"{finding['file']}:{finding['range']['start']['line']}: {finding['code']}: {finding['message']}"


def said(finding):
    """The same without its line, which a mistake above it may move."""
    return finding["file"], finding["code"], finding["message"]


def made_of():
    """A name for the gate as it is: what one version of it found is not what another would."""
    parts = [HERE / "gate.py", HERE / "sources.json", *sorted((HERE / "planted").glob("*.jsonl"))]
    return hashlib.sha256(b"".join(part.read_bytes() for part in parts)).hexdigest()[:12]


class Commit:
    """A commit, a checkout of it, its build and what that build says."""

    def __init__(self, work, name):
        self.id = git("rev-parse", name + "^{commit}")
        self.work = work
        # One for every commit, each in turn: a build kept from another place may hold its paths.
        self.checkout = work / "checkout"
        self.kept = work / "results" / made_of() / self.id
        self.kept.mkdir(parents=True, exist_ok=True)
        self.binary = work / "builds" / self.id
        self.binary.parent.mkdir(exist_ok=True)

    def environment(self):
        return {**os.environ, "CARGO_TARGET_DIR": str(self.work / "target"), "INSTA_UPDATE": "no", "CARGO_TERM_COLOR": "never"}

    def check_out(self):
        if not (self.checkout / ".git").exists():
            git("worktree", "prune")
            git("worktree", "add", "--force", "--detach", str(self.checkout), self.id)
        done = run("git", "-C", self.checkout, "checkout", "--force", "--detach", self.id)
        left = run("git", "-C", self.checkout, "clean", "-fdq")
        if done.returncode or left.returncode:
            sys.exit(f"cannot check out {self.id[:7]}: {done.stderr}")

    def build(self):
        if self.binary.exists():
            return
        self.check_out()
        done = run("cargo", "build", "--release", cwd=self.checkout, env=self.environment())
        if done.returncode:
            sys.exit(f"{self.id[:7]} does not build:\n{done.stderr[-3000:]}")
        shutil.copy2(self.work / "target/release/duckproof", self.binary)

    def remembered(self, name, find):
        path = self.kept / (name + ".json")
        if not path.exists():
            answer = find()
            path.write_text(json.dumps(answer))
        return json.loads(path.read_text())

    def tests(self):
        self.check_out()
        done = run("cargo", "test", "--workspace", "--no-fail-fast", cwd=self.checkout, env=self.environment())
        output = done.stdout + done.stderr
        failed = re.findall(r"^test (\S+) \.\.\. FAILED", output, re.M)
        passed = sum(map(int, re.findall(r"^test result: .*?(\d+) passed", output, re.M)))
        if done.returncode and not failed:
            failed = ["cargo test: " + output[-1500:]]
        return {"passed": passed, "failed": failed}

    def clippy(self):
        self.check_out()
        done = run("cargo", "clippy", "--workspace", "--message-format", "json", cwd=self.checkout, env=self.environment())
        if done.returncode:
            return None
        # Without where each is: what comes before it moves it.
        messages = [json.loads(line) for line in done.stdout.splitlines()]
        return sorted(
            f"{warning['message']['spans'][0]['file_name']}: {warning['message']['message']}"
            for warning in messages
            if warning.get("reason") == "compiler-message" and warning["message"]["spans"]
        )

    def corpus(self):
        root = self.work / "fetched/corpus"
        units = []
        for package in sorted(root.iterdir()):
            if package.name == "stdlib":
                units += [("stdlib/" + part.name, package, [part.name]) for part in sorted(package.iterdir()) if part.is_dir()]
                units.append(("stdlib", package, sorted(part.name for part in package.glob("*.py"))))
            else:
                # What is imported from it, and not the scripts beside that: with `isympy.py`, which
                # runs a session, checking sympy does not come to an end.
                parts = [part for part in sorted(package.iterdir()) if part.is_dir() and part.suffix not in (".dist-info", ".data")]
                held = [part.name for part in parts if next(part.rglob("*.py"), None)]
                units.append((package.name, package, held or sorted(part.name for part in package.glob("*.py"))))
        with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
            answers = pool.map(lambda unit: check(self.binary, unit[1], unit[2]), units)
            return {
                name: answer if isinstance(answer, str) else [shown(finding) for finding in errors(answer)]
                for (name, *_), answer in zip(units, answers)
            }

    def planted(self, project):
        """What is said of the project as it is, and of it with each mistake in turn."""
        mistakes = planted_in(project)
        with tempfile.TemporaryDirectory(dir=self.work) as scratch:
            copies = queue.Queue()
            for number in range(AT_ONCE):
                copy = pathlib.Path(scratch) / str(number)
                shutil.copytree(self.work / "fetched/planted" / project, copy)
                copies.put(copy)
            clean = check(self.binary, self.work / "fetched/planted" / project, [TARGET[project]])
            already = collections.Counter(map(said, errors(clean)))

            def judge(mistake):
                copy = copies.get()
                target = copy / TARGET[project]
                path = target / mistake["file"] if target.is_dir() else target
                source = path.read_bytes().decode()
                start, end, replacement = mistake["cut"]
                try:
                    path.write_bytes((source[:start] + replacement + source[end:]).encode())
                    found = check(self.binary, copy, [TARGET[project]])
                finally:
                    path.write_bytes(source.encode())
                    copies.put(copy)
                if isinstance(found, str):
                    return {"stopped": found, "new": []}
                left = collections.Counter(already)
                new = []
                for finding in errors(found):
                    if left[said(finding)]:
                        left[said(finding)] -= 1
                    else:
                        new.append({"shown": shown(finding), "about": about(finding, mistake)})
                return {"stopped": None, "new": new}

            with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
                answers = list(pool.map(judge, mistakes))
        return {"clean": clean if isinstance(clean, str) else [shown(finding) for finding in errors(clean)], "mistakes": answers}

    def cost(self, name):
        done = run("valgrind", "--tool=cachegrind", "--cache-sim=no", "--cachegrind-out-file=/dev/null",
                   self.binary, "check", self.work / "fetched" / TIMED[name])
        counted = re.search(r"I\s+refs:\s+([\d,]+)", done.stderr)
        return int(counted[1].replace(",", "")) if counted else sys.exit("valgrind counted nothing: is it installed?")


def planted_in(project):
    return [json.loads(line) for line in (HERE / "planted" / (project + ".jsonl")).read_text().splitlines()]


def about(finding, mistake):
    """Whether an error is plainly about a planted mistake: it is on its line, as is what it points
    to, or it names what the mistake is made with."""
    places = [finding, *finding["related"]]
    end = mistake["line"] + mistake["text"].count("\n")
    on_it = any(place["file"].endswith(mistake["file"]) and place["range"]["start"]["line"] <= end
                and place["range"]["end"]["line"] >= mistake["line"] for place in places)
    said_of_it = " ".join([finding["message"], *(place["message"] for place in finding["related"])])
    return on_it or re.search(rf"\b{re.escape(mistake['detail'])}(_x)?\b", said_of_it) is not None


def is_caught(answer):
    return any(new["about"] for new in answer["new"])


class Verdict:
    def __init__(self):
        reviewed = HERE / "reviewed.jsonl"
        lines = reviewed.read_text().splitlines() if reviewed.exists() else []
        self.reviewed = {json.loads(line)["finding"] for line in lines}
        self.wrong, self.to_read = [], []

    def read(self, finding):
        if finding not in self.reviewed:
            self.to_read.append(finding)

    def hold(self, holds, what):
        if not holds:
            self.wrong.append(what)

    def give(self):
        for title, listed in (("WRONG", self.wrong), ("TO READ, then list in reviewed.jsonl or fix", self.to_read)):
            if listed:
                print(f"\n{title}:", *listed, sep="\n- ")
        passed = not self.wrong and not self.to_read
        print("\nPASS" if passed else "\nFAIL")
        sys.exit(not passed)


def judge_corpus(verdict, old, new):
    for unit, found in new.items():
        before = old[unit]
        if isinstance(found, str):
            # Even where it did before: a package passed over in silence is one not checked.
            verdict.hold(False, f"{unit}: the checker {found}")
            continue
        for finding in found:
            if isinstance(before, str) or finding not in before:
                verdict.read(f"{unit} {finding}")


def judge_planted(verdict, project, old, new):
    """What is caught before and after, of the mistakes that break the project's tests."""
    held_out = project == HELD_OUT
    for finding in new["clean"] if isinstance(new["clean"], list) else []:
        if finding not in old["clean"]:
            verdict.read(f"{project} as it is: {finding}")
    verdict.hold(isinstance(new["clean"], list), f"{project}: the checker {new['clean']}")
    counts, lost, stopped = [0, 0], [], 0
    for mistake, before, after in zip(planted_in(project), old["mistakes"], new["mistakes"]):
        name = f"{project} {mistake['file']}:{mistake['line']} {mistake['operator']} ({mistake['detail']})"
        stopped += after["stopped"] is not None and before["stopped"] is None
        # One read and found right counts as one about the mistake.
        read_right = any(f"{name}: {found['shown']}" in verdict.reviewed for found in after["new"])
        was, now = bool(before["new"]), is_caught(after) or read_right
        if mistake["killed"]:
            counts[0] += was
            counts[1] += now or (was and bool(after["new"]))
        if was and not after["new"]:
            lost.append(name)
        if not was and after["new"] and not now and not held_out:
            verdict.read(f"{name}: {after['new'][0]['shown']}")
    verdict.hold(not stopped, f"{project}: the checker newly stops on {stopped} planted mistakes")
    if held_out:
        verdict.hold(not lost, f"{project}, held out: {len(lost)} mistakes no longer caught")
    else:
        for name in lost:
            verdict.hold(False, f"no longer caught: {name}")
    return counts


def main():
    arguments = sys.argv[1:]
    option = lambda name, other: arguments[arguments.index(name) + 1] if name in arguments else other
    if not arguments or arguments[0].startswith("-"):
        sys.exit(__doc__)
    work = pathlib.Path(arguments[0]).resolve()
    if git("status", "--porcelain"):
        sys.exit("commit first: the gate judges a commit")
    fetch.main(work / "fetched")
    head, base = Commit(work, option("--head", "HEAD")), Commit(work, option("--base", "origin/dev"))
    start = Commit(work, option("--start", base.id))
    verdict = Verdict()
    commits = {commit.id: commit for commit in (start, base, head)}

    changed = set(git("diff", "--name-only", f"{base.id}..{head.id}", "--", *CLOSED).splitlines()) - OPEN
    verdict.hold(not changed, f"the gate itself is changed, which is for the user to decide: {', '.join(sorted(changed))}")
    verdict.hold(run("git", "-C", REPO, "merge-base", "--is-ancestor", base.id, head.id).returncode == 0,
                 "the base is not an ancestor: merge it first")
    for commit in commits.values():
        commit.build()
    tests = head.remembered("tests", head.tests)
    lints = [commit.remembered("clippy", commit.clippy) for commit in (base, head)]
    print(f"tests: {tests['passed']} passed, {len(tests['failed'])} failed", flush=True)
    verdict.hold(not tests["failed"], f"tests fail: {', '.join(tests['failed'])}")
    verdict.hold(lints[1] is not None, "clippy does not finish")
    more = collections.Counter(lints[1] or []) - collections.Counter(lints[0] or [])
    verdict.hold(not more, f"clippy says more: {'; '.join(more)}")

    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        asked = {(commit.id, name): pool.submit(commit.remembered, "cost-" + name, lambda commit=commit, name=name: commit.cost(name))
                 for commit in commits.values() for name in TIMED}
        costs = {key: answer.result() for key, answer in asked.items()}
    for name in TIMED:
        for since, budget, what in ((base, ROUND_BUDGET, "the base"), (start, RUN_BUDGET, "the start of the run")):
            more = costs[head.id, name] / costs[since.id, name] - 1
            print(f"instructions on {name}: {more:+.2%} on {what}", flush=True)
            verdict.hold(more <= budget, f"checking {name} takes {more:.2%} more than {what}: at most {budget:.0%}")

    # The rest takes minutes: not for a change that has failed already.
    if verdict.wrong:
        verdict.give()
    judge_corpus(verdict, *(commit.remembered("corpus", commit.corpus) for commit in (base, head)))
    print("working code checked", flush=True)
    if verdict.wrong or verdict.to_read:
        verdict.give()
    for project in [*TUNED, HELD_OUT]:
        answers = [commit.remembered("planted-" + project, lambda: commit.planted(project)) for commit in (base, head)]
        was, now = judge_planted(verdict, project, *answers)
        total = sum(bool(mistake["killed"]) for mistake in planted_in(project))
        print(f"{project}{', held out' if project == HELD_OUT else ''}: {was} -> {now} of {total}", flush=True)

    verdict.give()


if __name__ == "__main__":
    main()
