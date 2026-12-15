# Assigning to a subscription (7.2; `dict.__setitem__`, `list.__setitem__`): `d[k] = v` adds `v`
# under `k`, or replaces the value under a key equal to `k`. After it, each value the dict holds
# is one it held or `v`; a kind of value it held may be gone, if `k` was the only key holding it.
# Removing (`pop`, `del d[k]`) is the same. What is put in stays as it is.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os


class Entry(object):
    def __init__(self, name):
        self.name = name


class Other(object):
    kind = "other"


# Objects put in under names not known, in a loop: each stays as it is.
registry = {}
for name in sorted(os.environ)[:3]:
    registry[name] = Entry("registered")
first = Entry("first")
registry[os.environ.get("FIRST", "first")] = first
reveal_type(first.name)  # expect: Literal["first"]
other = Other()
registry[os.environ.get("OTHER", "other")] = other
reveal_type(other.kind)  # expect: Literal["other"]
reveal_type(first.name)  # expect: Literal["first"]

# An object kept in a memo under its `id`, as `copy.deepcopy` and django's `__deepcopy__` keep
# it, and the object it was copied from in a list under the memo's.
memo = {}
original = Entry("original")
copied = Entry("copied")
memo[id(original)] = copied
memo[id(memo)] = [original]
reveal_type(copied.name)  # expect: Literal["copied"]
reveal_type(original.name)  # expect: Literal["original"]
reveal_type(len(memo))  # expect: Literal[2]

# A list's item replaced at an index not known.
entries = [Entry("one"), Other()]
replacement = Entry("replacement")
entries[len(os.environ) % 2] = replacement
reveal_type(replacement.name)  # expect: Literal["replacement"]
reveal_type(len(entries))  # expect: Literal[2]

# Removed under a key not known: what is left is as it was.
kept = Entry("kept")
pool = {"kept": kept, "other": Other()}
pool.pop(os.environ.get("DROP", "other"), None)
reveal_type(kept.name)  # expect: Literal["kept"]

# No key goes when another is put in: one the dict held is in it still, and holds what it did
# unless the key is equal to it.
options = {"name": "first", "size": 3}
options["pid_" + str(os.getpid())] = [1]
reveal_type("name" in options)  # expect: Literal[True]
reveal_type("size" not in options)  # expect: Literal[False]
reveal_type(options["name"])  # expect: Literal["first"]
reveal_type(options.get("size"))  # expect: Literal[3]
reveal_type(options.setdefault("size", "none"))  # expect: Literal[3]
# A number is equal to no string.
options[os.getpid()] = None
reveal_type(options["size"])  # expect: Literal[3]
# Put in anew, under a key written out.
options["name"] = "second"
reveal_type(options["name"])  # expect: Literal["second"]
options["added"] = 1.5
reveal_type(options["added"])  # expect: Literal[1.5]
# A copy holds the same, and an update replaces what it names.
again = options.copy()
again.update({"size": 4})
reveal_type(again["size"])  # expect: Literal[4]
reveal_type(again["name"])  # expect: Literal["second"]
reveal_type(options["size"])  # expect: Literal[3]
# Taken out under its own key.
reveal_type(options.pop("size"))  # expect: Literal[3]
reveal_type(options.get("size", "gone"))  # expect: Literal["gone"]
reveal_type(options["name"])  # expect: Literal["second"]
# Updated with a dict whose keys are not all known.
settings = {"debug": True}
settings.update({str(os.getpid()): "pid"})
reveal_type("debug" in settings)  # expect: Literal[True]
reveal_type(settings["debug"])  # expect: Literal[True]
# Under a key that may be the one held: the key is there, and what it holds is either.
either = {"PATH": 1}
either[sorted(os.environ)[0]] = 1
reveal_type("PATH" in either)  # expect: Literal[True]
reveal_type(either["PATH"])  # expect: Literal[1]
