# Going through an object asks it for an iterator, and one that has none raises `TypeError` (3.3.7):
# in a loop, where it is unpacked (7.2), and in what the library goes through as it is called,
# whatever that does with it afterwards. Not where what is made asks only once gone through itself.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import collections
import functools
import itertools
import math

try:
    itertools.chain.from_iterable(None)
    chain_from = "went"
except TypeError:
    chain_from = "raised"
reveal_type(chain_from)  # expect: Literal["raised"]

try:
    itertools.islice(None, 2)
    islice = "went"
except TypeError:
    islice = "raised"
reveal_type(islice)  # expect: Literal["raised"]

try:
    itertools.tee(3)
    tee = "went"
except TypeError:
    tee = "raised"
reveal_type(tee)  # expect: Literal["raised"]

try:
    itertools.accumulate(3)
    accumulate = "went"
except TypeError:
    accumulate = "raised"
reveal_type(accumulate)  # expect: Literal["raised"]

try:
    itertools.cycle(None)
    cycle = "went"
except TypeError:
    cycle = "raised"
reveal_type(cycle)  # expect: Literal["raised"]

try:
    itertools.groupby(3)
    groupby = "went"
except TypeError:
    groupby = "raised"
reveal_type(groupby)  # expect: Literal["raised"]

try:
    itertools.takewhile(bool, None)
    takewhile = "went"
except TypeError:
    takewhile = "raised"
reveal_type(takewhile)  # expect: Literal["raised"]

try:
    itertools.dropwhile(bool, 3)
    dropwhile = "went"
except TypeError:
    dropwhile = "raised"
reveal_type(dropwhile)  # expect: Literal["raised"]

try:
    itertools.filterfalse(bool, None)
    filterfalse = "went"
except TypeError:
    filterfalse = "raised"
reveal_type(filterfalse)  # expect: Literal["raised"]

try:
    itertools.starmap(max, 3)
    starmap = "went"
except TypeError:
    starmap = "raised"
reveal_type(starmap)  # expect: Literal["raised"]

try:
    itertools.combinations(3, 2)
    combinations = "went"
except TypeError:
    combinations = "raised"
reveal_type(combinations)  # expect: Literal["raised"]

try:
    itertools.combinations_with_replacement(3, 2)
    with_replacement = "went"
except TypeError:
    with_replacement = "raised"
reveal_type(with_replacement)  # expect: Literal["raised"]

try:
    itertools.permutations(3)
    permutations = "went"
except TypeError:
    permutations = "raised"
reveal_type(permutations)  # expect: Literal["raised"]

try:
    itertools.compress(3, [1])
    compress = "went"
except TypeError:
    compress = "raised"
reveal_type(compress)  # expect: Literal["raised"]

try:
    itertools.pairwise(None)
    pairwise = "went"
except TypeError:
    pairwise = "raised"
reveal_type(pairwise)  # expect: Literal["raised"]

try:
    collections.deque(3)
    deque = "went"
except TypeError:
    deque = "raised"
reveal_type(deque)  # expect: Literal["raised"]

try:
    collections.deque().extend(3)
    deque_extend = "went"
except TypeError:
    deque_extend = "raised"
reveal_type(deque_extend)  # expect: Literal["raised"]

try:
    collections.deque().extendleft(3)
    deque_extendleft = "went"
except TypeError:
    deque_extendleft = "raised"
reveal_type(deque_extendleft)  # expect: Literal["raised"]

try:
    functools.reduce(max, None)
    reduce = "went"
except TypeError:
    reduce = "raised"
reveal_type(reduce)  # expect: Literal["raised"]

try:
    math.fsum(3)
    fsum = "went"
except TypeError:
    fsum = "raised"
reveal_type(fsum)  # expect: Literal["raised"]

try:
    math.prod(3)
    prod = "went"
except TypeError:
    prod = "raised"
reveal_type(prod)  # expect: Literal["raised"]

try:
    "".join(None)
    str_join = "went"
except TypeError:
    str_join = "raised"
reveal_type(str_join)  # expect: Literal["raised"]

try:
    b"".join(3)
    bytes_join = "went"
except TypeError:
    bytes_join = "raised"
reveal_type(bytes_join)  # expect: Literal["raised"]

try:
    dict.fromkeys(3)
    fromkeys = "went"
except TypeError:
    fromkeys = "raised"
reveal_type(fromkeys)  # expect: Literal["raised"]

try:
    [].extend(3)
    list_extend = "went"
except TypeError:
    list_extend = "raised"
reveal_type(list_extend)  # expect: Literal["raised"]

try:
    {1}.update(3)
    set_update = "went"
except TypeError:
    set_update = "raised"
reveal_type(set_update)  # expect: Literal["raised"]

try:
    {1}.union([2], 3)
    set_union = "went"
except TypeError:
    set_union = "raised"
reveal_type(set_union)  # expect: Literal["raised"]

try:
    {1}.isdisjoint(None)
    set_disjoint = "went"
except TypeError:
    set_disjoint = "raised"
reveal_type(set_disjoint)  # expect: Literal["raised"]

try:
    sum(None)
    summed = "went"
except TypeError:
    summed = "raised"
reveal_type(summed)  # expect: Literal["raised"]

try:
    any(3)
    any_of = "went"
except TypeError:
    any_of = "raised"
reveal_type(any_of)  # expect: Literal["raised"]

try:
    all(None)
    all_of = "went"
except TypeError:
    all_of = "raised"
reveal_type(all_of)  # expect: Literal["raised"]

try:
    (3)[1:]
    sliced = "went"
except TypeError:
    sliced = "raised"
reveal_type(sliced)  # expect: Literal["raised"]

try:
    first, second = 3
    spread = "went"
except TypeError:
    spread = "raised"
reveal_type(spread)  # expect: Literal["raised"]

try:
    itertools.chain(None)
    later = "went"
except TypeError:
    later = "raised"
reveal_type(later)  # expect: Literal["went"]
