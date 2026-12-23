# Setting an attribute under a name worked out as the program runs (`setattr`, `object.__setattr__`,
# the object's `__dict__`, `exec`) is assigning `object.name` (3.3.2, 7.2): a read finds it from
# then on.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import functools
import json
import threading

# No name of an attribute below is written in a string.
values = json.loads(json.dumps(dict(filled=1, listed=1, bound=1, asked=1, run=1, threaded=1, typed=1)))
filled, listed, bound, asked, run, threaded, typed = values
more = json.loads(json.dumps(dict(
    picked=1, sliced=1, several=1, made=1, called=1, passed=1, inside=1, reduced=1, second=1, deep=1,
)))
# An index, and a slice, that nothing here says is one.
first = json.loads("0")
part = eval("slice(0, 1)")


def fill(target):
    for key, value in values.items():
        setattr(target, key, value)


class Filled:
    def go(self):
        return self.filled


one = Filled()
fill(one)
reveal_type(one.go())  # expect: Literal[1]


class Listed:
    def go(self):
        return self.listed


several = [Listed(), Listed()]
for each in several:
    fill(each)
reveal_type(several[0].go())  # expect: Literal[1]


class Bound:
    def go(self):
        return self.bound


held = Bound()
put = held.__setattr__
put(bound, 1)
reveal_type(held.go())  # expect: Literal[1]


class Asked:
    def go(self):
        return self.asked


holder = Asked()
getattr(holder, "__dict__")[asked] = 1
reveal_type(holder.go())  # expect: Literal[1]


class Run:
    def go(self):
        return self.run


runner = Run()
exec(f"runner.{run} = 1", {"runner": runner})
reveal_type(runner.go())  # expect: Literal[1]


class Threaded:
    def go(self):
        return self.threaded


shared = Threaded()
thread = threading.Thread(target=fill, args=(shared,))
thread.start()
thread.join()
reveal_type(shared.go())  # expect: Literal[1]


class Typed:
    def go(self):
        return self.typed


fill(Typed)
reveal_type(Typed().go())  # expect: Literal[1]


# --- What an item read by an index not known is given (6.3.3): the item is one of the list's, and a
# slice of the list holds the same ones.
def fill_more(target):
    for key in more:
        setattr(target, key, 1)


class Picked:
    def go(self):
        return self.picked


[Picked][first].picked_plainly = "plain"
fill_more([Picked][first])
reveal_type(Picked().go())  # expect: Literal[1]
reveal_type(Picked.picked_plainly)  # expect: Literal["plain"]


class PickedObject:
    def go(self):
        return self.picked


one_of_these = PickedObject()
fill_more((one_of_these, None)[first])
reveal_type(one_of_these.go())  # expect: Literal[1]


class Sliced:
    def go(self):
        return self.sliced


for each in [Sliced][part]:
    fill_more(each)
reveal_type(Sliced().go())  # expect: Literal[1]


class Several:
    def go(self):
        return self.several


fill_more([Several, one_of_these][part][0])
reveal_type(Several().go())  # expect: Literal[1]


class Asked2:
    def go(self):
        return self.picked


fill_more([Asked2].__getitem__(first))
reveal_type(Asked2().go())  # expect: Literal[1]


# So where the call that reads the item is deep in others.
class Deep:
    def go(self):
        return self.deep


def down(classes, depth):
    if depth:
        return down(classes, depth - 1)
    fill_more(classes[first])


down([Deep], 60)
reveal_type(Deep().go())  # expect: Literal[1]


# --- `setattr` held as a value is the same function (Library Reference, `setattr`), and what
# `functools.partial` makes of it calls it with what it was given first.
class Made:
    def go(self):
        return self.made


list(map(functools.partial(setattr, Made), more, more.values()))
reveal_type(Made().go())  # expect: Literal[1]


class Called:
    def go(self):
        return self.called


give = functools.partial(functools.partial(setattr, Called))
for key in more:
    give(key, 1)
reveal_type(Called().go())  # expect: Literal[1]


class Passed:
    def go(self):
        return self.passed


list(map(setattr, [Passed] * len(more), more, more.values()))
reveal_type(Passed().go())  # expect: Literal[1]


# A partial of the program's own function calls that.
def label(target, text):
    target.label = text
    return text


class Labelled:
    label = "none"


reveal_type(list(map(functools.partial(label, Labelled), ["given"])) == ["given"])  # expect: Literal[True]
reveal_type(Labelled.label)  # expect: Literal["given"]


# --- A class handed to a library in a collection is handed to it.
class Inside:
    def go(self):
        return self.inside


thread = threading.Thread(target=lambda classes: fill_more(classes[0]), args=([Inside],))
thread.start()
thread.join()
reveal_type(Inside().go() if more else 1)  # expect: Literal[1]


# --- A lambda, or a function given the object second, that a library calls.
class Reduced:
    def go(self):
        return self.reduced


reveal_type(functools.reduce(lambda o, k: (setattr(o, k, 1), o)[1], more, Reduced()).go())  # expect: Literal[1]


class Second:
    def go(self):
        return self.second


def put_on(key, target):
    setattr(target, key, 1)


last = Second()
for key in more:
    thread = threading.Thread(target=put_on, args=(key, last))
    thread.start()
    thread.join()
reveal_type(last.go())  # expect: Literal[1]
