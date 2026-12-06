# A loop that goes round a number of times not known (20 here), and keeps changing what it
# holds past the cap on passes: nothing it changes is taken as known.
import os

rounds = int(os.environ.get("ROUNDS", "20"))
a1 = 1
a2 = 1
a3 = 1
a4 = 1
a5 = 1
a6 = 1
a7 = 1
a8 = 1
a9 = 1
a10 = 1
a11 = 1
a12 = 's'
for _ in range(rounds):
    a1 = a2
    a2 = a3
    a3 = a4
    a4 = a5
    a5 = a6
    a6 = a7
    a7 = a8
    a8 = a9
    a9 = a10
    a10 = a11
    a11 = a12
reveal_type(a1)
if a1 == 1:
    reveal_type("wrong branch")
else:
    reveal_type("right branch")
