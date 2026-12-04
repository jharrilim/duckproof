# A `return`, `break` or `continue` in a `finally` discards the exception in flight (legal on
# Python 3.13; a SyntaxWarning from 3.14). duckproof runs the `finally` on the way out
# (infer/flow.rs `infer_try`, `run_pending`) but still treats what the body raises as
# escaping, so what the body requires of a parameter is required of every caller.
#
# was: error[type::duck-constraint] at line 22 ("`Obj` cannot be passed as `o`: missing
#          attribute `missing`") and at line 35 (its elements: missing attribute `missing`).
# Python:  both calls run without raising; reveal 'swallowed' and [].


class Obj:
    pass


def best_effort_close(o):
    try:
        o.missing
    finally:
        return "swallowed"


reveal_type(best_effort_close(Obj()))   # error: duck-constraint (Python: 'swallowed')


def close_all(items):
    closed = []
    for o in items:
        try:
            o.missing
        finally:
            continue
    return closed


reveal_type(close_all([Obj()]))         # error: duck-constraint (Python: [])
