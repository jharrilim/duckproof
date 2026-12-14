# A module whose functions change what it holds.
count = [0]
seen = {"calls": 0}
label = "counters"


def bump():
    count[0] += 1


class Tally(object):
    total = 0

    def __init__(self):
        Tally.total += 1
