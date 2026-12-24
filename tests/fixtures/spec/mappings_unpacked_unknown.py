# `f(**mapping)` (6.3.4): what is unpacked is a mapping whose keys are strings, each passed as a
# keyword, or the call raises. Where the call goes on, one that is not known passed some keywords:
# a parameter with a default has it or what it was given, `**kw` holds the rest, and the body runs.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import json


class Box:
    def __init__(self):
        self.n = 1


def rest(**kw):
    return "rest"


def optional(a=1, **kw):
    return "optional"


def required(a, b=2, **kw):
    return a


def mark(box, **kw):
    box.n = 2
    return "marked"


class Row:
    def save(self, force=False, **kw):
        self.saved = True
        return "saved"

    @classmethod
    def update(cls, data=None, **kw):
        return cls


data = json.loads('{"x": 1}')
reveal_type(rest(**data))  # expect: Literal["rest"]
reveal_type(optional(**data))  # expect: Literal["optional"]
reveal_type(required("a", **data))  # expect: Literal["a"]
reveal_type(Row().save(**data))  # expect: Literal["saved"]
reveal_type(Row.update(**data))  # expect: type[Row]
reveal_type(rest(y=1, **data))  # expect: Literal["rest"]

# --- An object passed beside it is changed as the body changes it.
box = Box()
reveal_type(mark(box, **data))  # expect: Literal["marked"]
reveal_type(box.n)  # expect: Literal[2]

# --- A dict with a key that is not known.
named = {"a": 3}
named[json.loads('"b"')] = 4
reveal_type(optional(**named))  # expect: Literal["optional"]

# --- What it holds is handed over, and may be changed there.
held = Box()


def change(**kw):
    for value in kw.values():
        value.n = "changed"


change(**{json.loads('"z"'): held})
reveal_type(held.n)  # expect: Literal["changed"]


# --- One read from an object, and one or an empty one.
class Options:
    def __init__(self):
        self.given = json.loads('{"x": 1}')


def with_options(options=None):
    return rest(**(options or {}))


reveal_type(rest(**Options().given))  # expect: Literal["rest"]
reveal_type(with_options())  # expect: Literal["rest"]
reveal_type(with_options(data))  # expect: Literal["rest"]
