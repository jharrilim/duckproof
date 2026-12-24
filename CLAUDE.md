# duckproof

## What is reported

Report the errors that would crash an actual program. Unused code does not need reporting on (decided by
the project's owner, 2026-12-24).

- That a call would fail if someone made it is not enough where nothing makes it. A method several classes
  inherit may crash on objects of one of them: say nothing unless something calls it on such an object
  (docutils' `Parser.parseending` on a `LoneCommand`).
