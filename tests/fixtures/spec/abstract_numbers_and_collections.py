# `numbers` registers `int` as an `Integral`, `float` as a `Real` and `complex` as a `Complex` (Library
# Reference, "numbers"), and no other builtin type. Of `collections.abc`, a class with no method of its own to
# ask for (`Sequence`, `Mapping`, `Set` and their mutable ones) has as instances only those of the types that
# inherit from it or are registered with it.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.
import collections.abc
import numbers

reveal_type(isinstance(3, numbers.Integral))  # expect: Literal[True]
reveal_type(isinstance(True, numbers.Integral))  # expect: Literal[True]
reveal_type(isinstance(3.5, numbers.Integral))  # expect: Literal[False]
reveal_type(isinstance(3.5, numbers.Real))  # expect: Literal[True]
reveal_type(isinstance(3.5, numbers.Number))  # expect: Literal[True]
reveal_type(isinstance("3", numbers.Number))  # expect: Literal[False]
reveal_type(isinstance([3], numbers.Integral))  # expect: Literal[False]
reveal_type(isinstance(None, numbers.Number))  # expect: Literal[False]

reveal_type(isinstance("ab", collections.abc.Sequence))  # expect: Literal[True]
reveal_type(isinstance("ab", collections.abc.MutableSequence))  # expect: Literal[False]
reveal_type(isinstance("ab", collections.abc.Mapping))  # expect: Literal[False]
reveal_type(isinstance([1], collections.abc.MutableSequence))  # expect: Literal[True]
reveal_type(isinstance([1], collections.abc.Mapping))  # expect: Literal[False]
reveal_type(isinstance({}, collections.abc.MutableMapping))  # expect: Literal[True]
reveal_type(isinstance({}, collections.abc.Sequence))  # expect: Literal[False]
reveal_type(isinstance(3, collections.abc.Sequence))  # expect: Literal[False]
reveal_type(isinstance({1}, collections.abc.Set))  # expect: Literal[True]
reveal_type(isinstance({1}, collections.abc.Sequence))  # expect: Literal[False]


# One of either, told apart.
def nodes(n):
    if isinstance(n, numbers.Integral):
        return list(range(n))
    return list(n)


for given, count in [([1, 2], 2), ("ab", 2), (3, 3)]:
    assert len(nodes(given)) == count
