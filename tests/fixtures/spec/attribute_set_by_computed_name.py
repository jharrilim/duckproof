# Setting an attribute under a name worked out as the program runs (`setattr`, `object.__setattr__`,
# the object's `__dict__`, `exec`) is assigning `object.name` (3.3.2, 7.2): a read finds it from
# then on.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import json
import threading

# No name of an attribute below is written in a string.
values = json.loads(json.dumps(dict(filled=1, listed=1, bound=1, asked=1, run=1, threaded=1, typed=1)))
filled, listed, bound, asked, run, threaded, typed = values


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
