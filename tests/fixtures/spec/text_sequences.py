# Strings, as the Python Library Reference defines them ("Text Sequence Type — str", "String
# Methods", "printf-style String Formatting", "Format String Syntax") with f-strings (language
# reference 2.4.3): building a string from pieces, splitting one, and the methods of `str`.
# Built from pieces that are all known, the result is known; from a string that is not, it is
# what the method is declared to give. Formatting that cannot work raises.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_count

name = "pkg"
count = 3
plain = "x" * (1 if unknown_count else 2)

# --- Joining and repeating.
reveal_type("a" + "b")  # expect: Literal["ab"]
reveal_type("ab" * 2)  # expect: Literal["abab"]
reveal_type(2 * "ab")  # expect: Literal["abab"]
reveal_type(".".join(["a", "b"]))  # expect: Literal["a.b"]
reveal_type(".".join(("a", name)))  # expect: Literal["a.pkg"]
reveal_type("".join([]))  # expect: Literal[""]
reveal_type(".".join(plain))  # expect: str

# --- printf-style formatting: `%s` gives `str()` of the value, `%r` its `repr()`, `%d` and
# `%i` an integer, `%%` a percent sign; one value, a tuple of them, or a mapping by name.
reveal_type("%s.%s" % (name, "models"))  # expect: Literal["pkg.models"]
reveal_type("%s" % name)  # expect: Literal["pkg"]
reveal_type("%d items" % count)  # expect: Literal["3 items"]
reveal_type("%i" % count)  # expect: Literal["3"]
reveal_type("%r" % name)  # expect: Literal["'pkg'"]
reveal_type("%s and %s" % (None, True))  # expect: Literal["None and True"]
reveal_type("100%% %s" % name)  # expect: Literal["100% pkg"]
reveal_type("%(a)s-%(b)s" % {"a": 1, "b": "x"})  # expect: Literal["1-x"]
reveal_type("%5s|%-5s|%03d" % ("a", "b", 7))  # expect: Literal["    a|b    |007"]
reveal_type("%s" % plain)  # expect: str

# --- The format string syntax, for `str.format` and f-strings alike: fields numbered by
# themselves or by hand, or named; `!r` and `!s`; fill, alignment, width, zero padding.
reveal_type("{}.{}".format(name, "models"))  # expect: Literal["pkg.models"]
reveal_type("{0}{1}{0}".format("a", "b"))  # expect: Literal["aba"]
reveal_type("{x}-{y}".format(x=1, y="z"))  # expect: Literal["1-z"]
reveal_type("{!r}".format(name))  # expect: Literal["'pkg'"]
reveal_type("{:>5}|{:<5}|{:^5}|{:*^5}".format("a", "b", "c", "d"))  # expect: Literal["    a|b    |  c  |**d**"]
reveal_type("{:03d}".format(7))  # expect: Literal["007"]
reveal_type("{{}}{}".format(1))  # expect: Literal["{}1"]
reveal_type(f"{name}.models")  # expect: Literal["pkg.models"]
reveal_type(f"{count:03d}")  # expect: Literal["003"]
reveal_type(f"{name!r}")  # expect: Literal["'pkg'"]
reveal_type(f"{name:>5}")  # expect: Literal["  pkg"]
reveal_type(format(count, "03d"))  # expect: Literal["003"]
reveal_type("{}".format(plain))  # expect: str

# --- `repr()` of a string quotes it as Python does: single quotes, unless it holds one and no
# double quote.
reveal_type(repr("pkg"))  # expect: Literal["'pkg'"]
reveal_type(repr("it's"))  # expect: Literal["\"it's\""]

# --- Splitting and taking apart.
reveal_type("pkg.models.Thing".rpartition("."))  # expect: tuple[Literal["pkg.models"], Literal["."], Literal["Thing"]]
reveal_type("pkg.models".partition("."))  # expect: tuple[Literal["pkg"], Literal["."], Literal["models"]]
reveal_type("pkg".rpartition("."))  # expect: tuple[Literal[""], Literal[""], Literal["pkg"]]
reveal_type("a.b.c".split("."))  # expect: list[Literal["a"] | Literal["b"] | Literal["c"]]
reveal_type("a.b.c".rsplit(".", 1))  # expect: list[Literal["a.b"] | Literal["c"]]
reveal_type("a b  c".split())  # expect: list[Literal["a"] | Literal["b"] | Literal["c"]]
reveal_type("pkg"[0])  # expect: Literal["p"]
reveal_type("pkg"[-1])  # expect: Literal["g"]
reveal_type(plain.split("."))  # expect: list[str]
reveal_type(plain.rpartition("."))  # expect: tuple[str, str, str]

# --- Other methods that make a new string.
reveal_type("pkg".replace("p", "q"))  # expect: Literal["qkg"]
reveal_type("test_x".removeprefix("test_"))  # expect: Literal["x"]
reveal_type("x.py".removesuffix(".py"))  # expect: Literal["x"]
reveal_type("7".zfill(3))  # expect: Literal["007"]
reveal_type("a".ljust(3, "-"))  # expect: Literal["a--"]
reveal_type("a".rjust(3))  # expect: Literal["  a"]
reveal_type("a".center(3, "*"))  # expect: Literal["*a*"]
reveal_type("hello world".title())  # expect: Literal["Hello World"]
reveal_type("hello".capitalize())  # expect: Literal["Hello"]
reveal_type(plain.replace("a", "b"))  # expect: str
reveal_type(plain.upper())  # expect: str

# --- Methods that answer a question about a string.
reveal_type("a.b.c".count("."))  # expect: Literal[2]
reveal_type("pkg".find("k"))  # expect: Literal[1]
reveal_type("pkg".find("z"))  # expect: Literal[-1]
reveal_type("123".isdigit())  # expect: Literal[True]
reveal_type("pkg".isidentifier())  # expect: Literal[True]
reveal_type(plain.startswith("x"))  # expect: bool

# --- Formatting that cannot work raises.
try:
    "%d" % "x"
    outcome = "formatted"
except TypeError:
    outcome = "TypeError"
reveal_type(outcome)  # expect: Literal["TypeError"]

try:
    "%s %s" % ("a",)
    outcome = "formatted"
except TypeError:
    outcome = "TypeError"
reveal_type(outcome)  # expect: Literal["TypeError"]

try:
    "{1}".format("a")
    outcome = "formatted"
except IndexError:
    outcome = "IndexError"
reveal_type(outcome)  # expect: Literal["IndexError"]

try:
    "{missing}".format(x=1)
    outcome = "formatted"
except KeyError:
    outcome = "KeyError"
reveal_type(outcome)  # expect: Literal["KeyError"]

try:
    ".".join(["a", 1])
    outcome = "joined"
except TypeError:
    outcome = "TypeError"
reveal_type(outcome)  # expect: Literal["TypeError"]


# --- How django builds the name of an app's models module.
class AppConfig(object):
    def __init__(self, entry):
        self.name = entry
        mod_path, _, cls_name = entry.rpartition(".")
        self.label = cls_name

    def models_module_name(self):
        return "%s.%s" % (self.name, "models")


config = AppConfig("tests.basic")
reveal_type(config.label)  # expect: Literal["basic"]
reveal_type(config.models_module_name())  # expect: Literal["tests.basic.models"]
