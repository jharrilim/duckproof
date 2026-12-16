# Calling a class gives an object of it, whatever its `__init__` does (3.3.1), also where that is
# too much work to follow to the end: this one makes others on two paths for each thing in it.
class Problem(Exception):
    def __init__(self, message, code=None):
        if isinstance(message, dict):
            for field, messages in message.items():
                messages = Problem(messages)
        else:
            for message in message:
                message = Problem(message)

    def show(self):
        return 1


def again(make, value=None):
    if value is None:
        value = make()
    raise value


def look(given: dict):
    problem = Problem(given["a"], code="b")
    reveal_type(problem is None)
    # What it holds is not known.
    reveal_type(problem.anything)
    problem.show(1)


# It is not `None`, so `make()`, which would fail, is not called.
def handed(given: dict):
    again(Problem, Problem(given["a"], code="b"))
