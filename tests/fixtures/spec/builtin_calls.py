# Calls of methods of builtin values and of builtin functions (6.3.4; Library Reference, "Built-in
# Types" and "Built-in Functions"): given more or fewer arguments than it takes, or one by a name it
# does not have, a builtin raises `TypeError`, as any other function does.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.

# Not what they take.
try:
    [].append()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [].append(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [].append(1, item=1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].insert(0)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].pop(0, 1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].sort(None)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].sort(cmp=None)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].index()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [].extend()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [].clear(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [].copy(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    [1].reverse(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.get()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.get('a', default=1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.setdefault()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.update(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.keys(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1: 2}.pop()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.items(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {}.popitem(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1}.add()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1}.add(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1}.remove()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1}.discard(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    {1}.union(key=1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    frozenset([1]).copy(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    (1,).index()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    (1,).count(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    (5).bit_length(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    (1.5).is_integer(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    True.bit_length(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    'a'.upper(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    'a'.join()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    'a'.join([], [])
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    'a'.split(by=1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    'a'.replace('a')
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    b'a'.decode(errors='a', by=1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    len()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    len([], [])
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    isinstance(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    setattr(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    getattr(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    hasattr(1, 'a', 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    print(1, stop='')
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    abs()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    sorted()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    sorted([], lambda a: a)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    sum()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    iter()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    next()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    repr()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    id(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    callable()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    ord()
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    divmod(1)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]
try:
    input(1, 2)
    was = "called"
except TypeError:
    was = "raised"
reveal_type(was)  # expect: Literal["raised"]

# What they take, in the forms they take it: none of these raises.
[].append(1)
[1].pop()
[1].pop(0)
[1].sort(key=None, reverse=True)
[1].index(1, 0, 5)
[3].insert(0, 1)
{}.get(1)
{}.get(1, 2)
{}.update(a=1)
{}.update({1: 2}, a=1)
{}.update([(1, 2)])
{}.update()
{}.setdefault(1)
{1: 2}.pop(3, None)
{1}.union()
{1}.union([2], [3])
{1}.update([2], [3])
(1,).index(1, 0)
(5).to_bytes(2, 'big', signed=True)
'a'.split(sep=None, maxsplit=1)
'a'.encode(errors='strict')
'a'.format(1, a=2)
len([])
getattr(1, 'a', 2)
print()
print(1, 2, sep='', end='\n', flush=True)
sorted([], key=None, reverse=True)
sum([1], start=2)
max(1, 2)
max([], default=1)
iter(int, 0)
next(iter([]), 1)
pow(2, 3, mod=5)
round(1.5, ndigits=1)

# Nothing is done by one that raises.
items = [1]
try:
    items.append(2, 3)
except TypeError:
    items.append(4)
reveal_type(items[1])  # expect: Literal[4]


# The names may mean something else.
def outer():
    def len():
        return 1

    return len()


reveal_type(outer())  # expect: Literal[1]


class Items(list):
    def append(self, first, second):
        return (first, second)


reveal_type(Items().append(1, 2))  # expect: tuple[Literal[1], Literal[2]]
