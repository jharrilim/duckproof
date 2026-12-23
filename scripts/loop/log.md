# Rounds of the loop

What `/loop /close-gaps` did, newest run last. A round that was dropped is written down too, with
why: it is not tried again the same way.

Each run starts with a heading of its own and the commit it began at:

    ## Run N, YYYY-MM-DD, from `COMMIT`

and each round is one entry under it:

    ### Round N: the rule (kept | dropped)
    - Rule: what Python does, and where the reference says so
    - Change: what the checker does now
    - Caught: toolz A -> B, peewee C -> D, boltons (held out) E -> F
    - Real bugs found in working code, or why it was dropped
    - Left: what of this rule is still not caught, and why

## Run 1, 2026-12-23, from `bbdb640`
