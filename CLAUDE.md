# duckproof

## What is reported

Report the errors that would crash an actual program. Unused code does not need reporting on (decided by
the project's owner, 2026-12-24).

- That a call would fail if someone made it is not enough where nothing makes it. A method several classes
  inherit may crash on objects of one of them: say nothing unless something calls it on such an object
  (docutils' `Parser.parseending` on a `LoneCommand`).
- A method that would crash for everyone who calls it is still an error, though nothing in the checked code
  calls it: a misspelled attribute no class ever sets (`type::unset-attribute`). In a library the callers
  are other people's programs.

## What was tried

`scripts/loop/log.md` says what was tried to close the gaps, by the loop or by hand, and what was ruled
out. Read its "Already settled" before suggesting or starting such work, and do not suggest again what is
there without something new to go on. Each piece of such work ends with an entry, also when it was dropped
or only looked at: what was tried, the scores, what failed and why, and "Already settled" brought up to
date.
