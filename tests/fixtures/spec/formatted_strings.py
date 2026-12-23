# Formatted string literals (2.4.3), `+` on strings (6.7), printf-style formatting and
# `str.format` (Library Reference, "Text Sequence Type"): where the text written out is known
# and what is put in is not, the value is a `str` that starts and ends with that text, and
# what depends only on that is known.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os

name = os.environ.get("GREETED", "world")

# An f-string starts with the text before its first field and ends with that after its last.
greeting = f"hello {name}!"
reveal_type(greeting)  # expect: Literal["hello world!"]
reveal_type(greeting.startswith("hello "))  # expect: Literal[True]
reveal_type(greeting.startswith("help"))  # expect: Literal[False]
reveal_type(greeting.endswith("!"))  # expect: Literal[True]
reveal_type(greeting.endswith("?"))  # expect: Literal[False]
reveal_type(greeting == "goodbye")  # expect: Literal[False]
reveal_type(greeting != "hello there?")  # expect: Literal[True]
reveal_type(greeting == "hello world!")  # expect: Literal[True]

# `+` keeps what each side starts or ends with, where each is a `str` itself: one of a
# subclass may answer `+` itself (`__radd__`), as a value taken from an annotation may be.
digits = str(len(name))
joined = "pre-" + digits
reveal_type(joined.startswith("pre"))  # expect: Literal[True]
reveal_type((joined + ".py").endswith(".py"))  # expect: Literal[True]
reveal_type((joined + ".py").startswith("pre-"))  # expect: Literal[True]
reveal_type((digits + ".py").startswith("pre-"))  # expect: Literal[False]
reveal_type(("pre-" + name).startswith("pre"))  # expect: Literal[True]

# A printf-style format, given values it formats as text, and `str.format`: the text before
# the first field and after the last, `%%` and `{{` read as one character.
count = len(name)
reveal_type(("%d items" % count).endswith(" items"))  # expect: Literal[True]
reveal_type(("100%% of %d" % count).startswith("100% of "))  # expect: Literal[True]
reveal_type("{}.base".format(name).endswith(".base"))  # expect: Literal[True]
reveal_type("{{{}}}".format(name).startswith("{"))  # expect: Literal[True]
reveal_type("{0}-{1}".format(name, name).startswith("-"))  # expect: Literal[False]

# Either of two such strings: what both start and end with.
either = f"a.{name}.z" if count else f"a.{name}.y"
reveal_type(either.startswith("a."))  # expect: Literal[True]
reveal_type(either.endswith(".z"))  # expect: Literal[True]

# A field of `str.format` may hold fields in its format spec ("Format String Syntax"): they are
# filled in, after the field's own value and in turn with automatic numbering, before the spec is
# applied. In printf-style formatting, `*` takes the width or precision from the next value.
width = 6
reveal_type("{:>{width}}".format("ab", width=width))  # expect: Literal["    ab"]
reveal_type("{:{}}|".format("ab", 4))  # expect: Literal["ab  |"]
reveal_type("%*d|" % (5, 42))  # expect: Literal["   42|"]
reveal_type("%-*s|" % (4, "x"))  # expect: Literal["x   |"]
reveal_type("%*d|" % (-3, 1))  # expect: Literal["1  |"]
reveal_type("%.*s|" % (2, "abc"))  # expect: Literal["ab|"]


def nested_or(given):
    try:
        return "{:>{width}}".format("ab", **given)
    except KeyError:
        return "no width"


def star_or(values):
    try:
        return "%*d" % values
    except TypeError:
        return "too few"


reveal_type(nested_or({"wdith": 3}))  # expect: Literal["no width"]
reveal_type(star_or((5,)))  # expect: Literal["too few"]
