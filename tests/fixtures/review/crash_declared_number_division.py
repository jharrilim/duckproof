# duckproof panics and reports nothing (does not finish):
#   thread panicked at crates/tycheck/src/infer/ops.rs:124: called `Option::unwrap()` on a `None` value
# Python: runs without raising and prints 5.0 and 2.5.
def depth(n) -> int:
    if n == 0:
        return 1
    return depth(n - 1)      # recursion: past eight levels the call gives the declared `int`


print(10 / depth(10) + 0)    # was: panic (int / declared int).  Python: 10.0


def size() -> float: ...     # a declaration gives a declared `float`; same panic with `size() + 1`
