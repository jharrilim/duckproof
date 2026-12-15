# A value that may be either of two (6.11 boolean operations, 6.13 conditional expressions, a
# name bound on one path of an `if`), one of them not known, is still the other one where it is
# that: what is then done to it (6.3.4 a call, 6.3.1 an attribute, 6.3.2 a subscription) is done
# to that one. A function called changes what its body changes, whatever the name it is called
# under may hold besides.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import functools
import json
import os
import threading

unknown = json.loads(os.environ.get("NOT_SET_ANYWHERE", "0"))


class Box(object):
    made = None

    def __init__(self):
        self.value = None

    def fill(self):
        self.value = 1


def filler(box):
    def fill():
        box.value = 1

    return fill


def call(function):
    function()


# --- Something that can be called.

by_closure = Box()
function = unknown or filler(by_closure)
function()
reveal_type(by_closure.value)  # expect: Literal[1] | None

by_conditional = Box()
function = unknown if unknown else filler(by_conditional)
function()
reveal_type(by_conditional.value)  # expect: Literal[1] | None

by_branch = Box()
function = filler(by_branch)
if unknown:
    function = unknown
function()
reveal_type(by_branch.value)  # expect: Literal[1] | None

by_global = Box()


def fill_global():
    by_global.value = 1


function = unknown or fill_global
function()
reveal_type(by_global.value)  # expect: Literal[1] | None

by_lambda = Box()
function = unknown or (lambda: by_lambda.fill())
function()
reveal_type(by_lambda.value)  # expect: Literal[1] | None

by_method = Box()
function = unknown or by_method.fill
function()
reveal_type(by_method.value)  # expect: Literal[1] | None

by_partial = Box()
function = unknown or functools.partial(filler(by_partial))
function()
reveal_type(by_partial.value)  # expect: Literal[1] | None

by_partial_argument = Box()
function = unknown or functools.partial(Box.fill, by_partial_argument)
function()
reveal_type(by_partial_argument.value)  # expect: Literal[1] | None

handed_on = Box()
call(unknown or filler(handed_on))
reveal_type(handed_on.value)  # expect: Literal[1] | None

run_by_library = Box()
thread = threading.Thread(target=unknown or filler(run_by_library))
thread.start()
thread.join()
reveal_type(run_by_library.value)  # expect: Literal[1] | None

kept_on_object = Box()
holder = Box()
holder.value = unknown or filler(kept_on_object)
holder.value()
reveal_type(kept_on_object.value)  # expect: Literal[1] | None

kept_in_dict = Box()
table = {"fill": unknown or filler(kept_in_dict)}
table["fill"]()
reveal_type(kept_in_dict.value)  # expect: Literal[1] | None

not_called = Box()
function = unknown or filler(not_called)
reveal_type(not_called.value)  # expect: None


# --- A class: made into an object, and changed.


class Counted(object):
    count = 0

    def __init__(self):
        Counted.count = 1


kind = unknown or Counted
kind()
reveal_type(Counted.count)  # expect: Literal[1] | Literal[0]


class Marked(object):
    mark = None


kind = unknown or Marked
kind.mark = 1
reveal_type(Marked.mark)  # expect: Literal[1] | None


# --- A tuple: what it holds.

in_tuple = Box()
pair = unknown or (in_tuple, 2)
pair[0].value = 1
reveal_type(in_tuple.value)  # expect: Literal[1] | None

unpacked = Box()
pair = unknown or (unpacked, 2)
first, second = pair
first.value = 1
reveal_type(unpacked.value)  # expect: Literal[1] | None

function_in_tuple = Box()
pair = unknown or (filler(function_in_tuple), 2)
pair[0]()
reveal_type(function_in_tuple.value)  # expect: Literal[1] | None

gone_through = Box()
for item in unknown or (gone_through,):
    item.value = 1
reveal_type(gone_through.value)  # expect: Literal[1] | None


# --- The collections, and an object itself.

in_list = Box()
items = unknown or [in_list]
items[0].value = 1
reveal_type(in_list.value)  # expect: Literal[1] | None

itself = Box()
either = unknown or itself
either.value = 1
reveal_type(itself.value)  # expect: Literal[1] | None


# --- One of two classes: only the one it is, is changed.


class First(object):
    mark = None


class Second(object):
    mark = None


chosen = First if os.environ.get("NOT_SET_ANYWHERE") else Second
chosen.mark = 1
reveal_type(First.mark)  # expect: Literal[1] | None
reveal_type(Second.mark)  # expect: Literal[1] | None
chosen.added = 1
reveal_type(hasattr(First, "added"))  # expect: bool


class Handed(object):
    mark = None




exec("def mark_unseen(kind):\n    kind.mark = 1\n")
mark_unseen(unknown or Handed)
reveal_type(Handed.mark)  # expect: Literal[1] | None


# --- A class called is not handed on (6.3.4): what runs is what makes an object of it.


class Made(object):
    limit = 10

    def __init__(self, **options):
        self.options = options


options = {}
options[os.environ.get("NOT_SET_ANYWHERE", "name")] = 1
kind = unknown or Made
kind(**options)
reveal_type(Made.limit)  # expect: Literal[10]


# --- A list that may be the one changed still holds what it held (3.1), and may hold what was
# put in.

held_before = Box()
first = [held_before]
second = []
either = first if os.environ.get("NOT_SET_ANYWHERE") is None else second
either.append(3)
first[0].value = 1
reveal_type(held_before.value)  # expect: Literal[1]

put_in = Box()
first = []
second = []
either = first if os.environ.get("NOT_SET_ANYWHERE") is None else second
either.append(put_in)
for item in first + second:
    item.value = 1
reveal_type(put_in.value)  # expect: Literal[1] | None

ran_first = Box()
ran_second = Box()
name = os.environ.get("NOT_SET_ANYWHERE", "name")
waiting = {}
waiting.setdefault(name, []).append(filler(ran_first))
waiting.setdefault(("a", "b"), []).append(ran_second.fill)
for function in waiting.pop(name, []):
    function()
reveal_type(ran_first.value)  # expect: Literal[1] | None
reveal_type(ran_second.value)  # expect: Literal[1] | None
