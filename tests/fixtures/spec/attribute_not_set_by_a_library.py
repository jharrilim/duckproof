# An object has the attributes the program gives it (3.3.2). Handing it to code outside the program
# (`pickle`, a list), or reading its `__dict__`, gives it none, so reading one that nothing sets
# still raises AttributeError.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import pickle


def outcome(call):
    try:
        call()
    except AttributeError:
        return "raised"
    return "read"


class Handed:
    def __init__(self):
        self.kept = 1

    def go(self):
        return self.keptt

    def holds(self):
        return [key for key, value in self.__dict__.items() if value]


handed = Handed()
copied = pickle.loads(pickle.dumps(handed))
reveal_type(handed.holds() == copied.holds())  # expect: Literal[True]
reveal_type(outcome(handed.go))  # expect: Literal["raised"]
reveal_type(outcome(copied.go))  # expect: Literal["raised"]
