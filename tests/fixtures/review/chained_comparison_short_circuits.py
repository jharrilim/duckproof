# `a < b < c` does not evaluate `c` when `a < b` is false.
state = "ready"


def clear():
    global state
    state = None
    return 0


5 < 0 < clear()
reveal_type(state.upper())
