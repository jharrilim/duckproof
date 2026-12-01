# Python 2 code: `except Error, e:` binds `e`, as `except Error as e:` does. Python 3 before 3.14
# does not parse it, and 3.14 reads it as catching the tuple `(Error, e)`; legacy code means the
# first, so `e` is not reported as undefined. (The ground-truth harness does not run this file.)
import sqlite3


def save(db):
    try:
        db.commit()
    except sqlite3.IntegrityError, e:
        db.rollback()
        raise RuntimeError(e)


# A division by a zero written out is written to raise (in a test, say): not reported. One the
# checker works out is.
def fail():
    return 1 / 0


def ratio():
    count = 10
    empty = count - count
    return count / empty                # error: division by zero
