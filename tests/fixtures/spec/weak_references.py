# Weak references, as the Python Library Reference defines them (`weakref`): `weakref.ref(obj)`
# makes a reference and runs nothing; calling it gives `obj` back, or `None` once `obj` is gone.
# `weakref.WeakMethod(method)` is the same for a bound method. `weakref.finalize(obj, func, *args)`
# keeps `func` and `args`, not `obj`, and calls `func(*args)` once `obj` is collected, or at exit.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import weakref

state = {"closed": False, "removed": False}


def close():
    state["closed"] = True
    return "closed"


# --- A reference runs nothing; called, it gives the function back.
reference = weakref.ref(close)
reveal_type(state["closed"])  # expect: Literal[False]
reveal_type(reference() is close)  # expect: Literal[True]
reveal_type(state["closed"])  # expect: Literal[False]
target = reference()
if target is not None:
    reveal_type(target())  # expect: Literal["closed"]
reveal_type(state["closed"])  # expect: Literal[True]


# --- A bound method, by `WeakMethod`.
class Counter(object):
    def __init__(self):
        self.count = 0

    def bump(self):
        self.count = self.count + 1
        return self.count


counter = Counter()
method = weakref.WeakMethod(counter.bump)
reveal_type(counter.count)  # expect: Literal[0]
bound = method()
if bound is not None:
    reveal_type(bound())  # expect: Literal[1]


# --- `finalize`: the callback runs later, not now; what it is handed is not handed on.
class Resource(object):
    pass


def removed():
    state["removed"] = True


resource = Resource()
finalizer = weakref.finalize(resource, removed)
reveal_type(state["closed"])  # expect: Literal[True]
reveal_type(counter.count)  # expect: Literal[1]


# --- As django's signals connect a receiver: a reference to it kept, and a finalizer that
# marks the signal when the receiver goes. Sending calls what each reference gives.
caches = {"default": "open"}


def close_caches(**kwargs):
    caches["default"] = "closed"


class Signal(object):
    def __init__(self):
        self.receivers = []
        self._dead_receivers = False

    def connect(self, receiver):
        reference = weakref.ref(receiver)
        weakref.finalize(receiver, self._remove_receiver)
        self.receivers.append(reference)

    def _remove_receiver(self, receiver=None):
        self._dead_receivers = True

    def send(self):
        for reference in self.receivers:
            receiver = reference()
            if receiver is not None:
                receiver()


request_finished = Signal()
request_finished.connect(close_caches)
reveal_type(caches["default"])  # expect: Literal["open"]
reveal_type(len(request_finished.receivers))  # expect: Literal[1]
request_finished.send()
reveal_type(caches["default"])  # expect: Literal["closed"]
