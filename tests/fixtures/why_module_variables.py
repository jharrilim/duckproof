# With `--why`, a module variable that holds something not known says what made it so.
import sys

ITEMS = [1, 2]
COUNT = 2
exec(sys.argv[1], globals())


def read():
    reveal_type(COUNT)
