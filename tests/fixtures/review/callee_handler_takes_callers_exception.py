# A failure that the *caller's* handler catches, raised inside a callee that has a `try` of
# its own, is taken by the callee's own handler. `report` (infer.rs) sets `caught` when any
# enclosing `try` on the `catching` stack catches the failure, including the caller's; the
# callee's `infer_try_body` (infer/flow.rs) then abandons its own body and runs its own
# handler, then resets `caught`, so the callee "returns normally" and what follows its `try`
# is checked as reached. Python: the AttributeError goes straight out of `load_user` to the
# caller's `except AttributeError`, and nothing after the callee's `try` runs.
#
# was: error[type::failing-call] at line 27: "this call fails: index 2 is out of range
#          for `tuple[Literal["id"], Literal["name"]]`".
# Python:  the statement runs without raising (prints "skipped a bad row").


class Row:
    pass


def load_user(row, columns):
    try:
        age = int(row.age)          # AttributeError for this row: not caught here
    except ValueError:
        age = 0
    return columns[2], age          # never reached for this row


try:
    load_user(Row(), ("id", "name"))
except AttributeError:
    print("skipped a bad row")
