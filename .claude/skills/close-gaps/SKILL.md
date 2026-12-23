---
name: close-gaps
description: One round of the loop that closes duckproof's error gaps on its own: choose the Python rule behind the most missed real errors, fix how the checker follows it, pass the gate (scripts/loop/gate.py), log the round and move `dev`. Use it when the user runs `/loop /close-gaps` or `/close-gaps`, or asks to start, continue or run the loop, or to work on the gaps autonomously.
---

# Close gaps, a round at a time

Meant to be run as `/loop /close-gaps`: each turn does one round, then schedules the next. Run as
`/close-gaps` alone, do one round and stop.

The goal is real errors caught, by what a run of the program would do. The score is only how that is
seen. A round that raises the score by saying something untrue has failed, whatever the gate says.

What stands between rounds is in git and in `scripts/loop/log.md`, not in the conversation: read the
log, not memory. `WORK` below is `~/.cache/duckproof-gate`.

## A round

1. **Start clean.** Fetch `origin/dev`. If it is ahead of the branch, merge it, and read what came in.
   The working tree must be clean; work left by a round that was cut off is finished or dropped first.
   Read `scripts/loop/log.md`. If this is a new run, write its heading, with the commit `dev` is at:
   that is `START`. Count the rounds under the heading: at five, stop (below).
2. **Choose the rule.** `python3 -I scripts/loop/report.py WORK misses origin/dev` lists what is missed.
   (If it was not judged yet, run the gate once with nothing changed.) Look at why the checker says
   nothing at each, and group them by the rule of Python that decides it, not by the kind of mistake.
   Take the rule behind the most of them that the log does not say was tried and dropped. Leave what
   the code cannot settle (an object nothing says the type of).
3. **Say what will hold.** Follow the `root-in-the-language` skill, steps 1 to 3. Before changing the
   checker, write the spec cases, and programs for `tests/fixtures/working.txt` that do work and that a
   careless version of the change would report: a subclass that adds the attribute, `hasattr` first,
   a handler around it, a wrong annotation, a name set through `setattr`. Run them all in Python.
4. **Change the checker,** where the rule lives. While working, build and try the programs; the gate is
   for the end. If it is not coming right after three real attempts, drop it.
5. **Update what the docs say** of the rule (`coverage/`, `reference/diagnostics.md`), and commit.
6. **Run the gate** in the background, and do nothing that needs the processor meanwhile:

   ```bash
   python3 -I scripts/loop/gate.py ~/.cache/duckproof-gate --start START
   ```

   Under "to read" are findings it cannot judge. Open the code at each. If the program would really
   fail there, add `{"finding": "...", "why": "..."}` to `reviewed.jsonl`, saying what fails. If not, or
   if it cannot be told, the change is wrong: fix the change. Fix the cause, never the one finding.
   Commit and run it again. Look at a few of the new catches too: is what each says true?
7. **Finish the round.**
   - *Passed:* write the entry in the log and commit it alone. Push the branch. Fetch `origin/dev` once
     more: if it has moved, merge it and run the gate again. Otherwise
     `git push origin HEAD:dev`, never with force.
   - *Dropped:* `git revert` what was committed, so that the tree is as `origin/dev` has it but for
     the log, and write in the entry what went wrong. Working programs and spec cases that are true
     without the change stay.
8. **Report,** in a few lines: the rule, what is caught now that was not, before and after on each
   project, any real bug found in working code, and anything dropped. Then schedule the next round, or
   stop.

## What only the user decides

Stop the loop and ask, when:

- five rounds are done;
- two rounds in a row caught nothing more;
- toolz and peewee went up in two rounds in a row and boltons, held out, did not: the work is being
  fitted to those two;
- what counts as an error is in question, or a warning would have to become one by a new policy;
- the change needs the checker rebuilt in some large part;
- nothing left in the list can be worked out from the code;
- the gate is wrong, or something it needs is gone.

To stop a loop, end it (`ScheduleWakeup` with `stop: true`), and say why in the log and to the user.
At the end of a run, bring the tables in `contributing/comparison.md` up to date, from
`report.py WORK rows toolz` and `rows peewee` through `scripts/mutation/table.py`.

## Never

- Move `main`, force a push, or open a pull request.
- Change `gate.py`, what it checks, the planted mistakes or `scripts/mutation/` in a round: the gate
  fails if they changed. If they should, that is the user's to say.
- Look at what is planted or missed in boltons, or read boltons to choose or shape a change. Only its
  count is known. (An error on boltons as it is comes under "to read", and is read.)
- Name a project, a library or a file in the checker to get a case right.
- Weaken a test, accept a snapshot without reading what changed in it, or add to `reviewed.jsonl`
  what was not read.
