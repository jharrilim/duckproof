# A `for` loop over a tuple runs its body once for each item in turn (8.3); over
# `reversed(seq)` (Library Reference, `reversed`), for each of the sequence's items, last
# first. Where the iterator `reversed` makes is held somewhere first, something else may have
# taken items from it.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


total = 0
for number in (1, 2, 3):
    total = total * 10 + number
reveal_type(total)  # expect: Literal[123]

backwards = 0
for number in reversed((1, 2, 3)):
    backwards = backwards * 10 + number
reveal_type(backwards)  # expect: Literal[321]

words = ("a", "b")
joined = ""
for word in reversed(words):
    joined = joined + word
reveal_type(joined)  # expect: Literal["ba"]


# --- Each class of an order in turn, as django's form metaclass collects fields.


class Named(object):
    fields = {"name": 1}


class Sized(Named):
    fields = {"size": 2}


class Plain(object):
    pass


class Both(Sized, Plain):
    pass


collected = {}
for base in reversed(Both.__mro__):
    if hasattr(base, "fields"):
        collected.update(base.fields)
reveal_type(collected["size"])  # expect: Literal[2]
reveal_type("name" in collected)  # expect: Literal[True]
reveal_type(len(collected))  # expect: Literal[2]

# --- An iterator held first: items may be taken from it elsewhere.

held = reversed((1, 2, 3))
next(held)
rest = 0
for number in held:
    rest = rest * 10 + number
reveal_type(rest)  # expect: Literal[21]
