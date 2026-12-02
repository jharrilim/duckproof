# `exec` and `eval` with a dictionary of their own run in that, not in the module: what the
# module holds is still known. With `globals()` they run in the module, and may change anything.
LIMIT = 3


def run_apart(code):
    exec(code, {"x": 1})
    eval(code, {})
    return LIMIT


def run_here(code):
    exec(code, globals())
    return LIMIT


reveal_type(run_apart("x"))  # Literal[3]
reveal_type(run_here("x"))  # Unknown
