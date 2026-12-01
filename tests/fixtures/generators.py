# Calling a generator function gives a generator, not what the body returns.
from unseen import source, session  # code the checker cannot see
def numbers(limit):
    for number in source(limit):
        yield number


result = numbers(3)
reveal_type(numbers)
reveal_type(result)
reveal_type(result is None)


# The same goes for a coroutine function.
async def fetch(client):
    return client.get()


reveal_type(fetch(session))


# A `yield` in a nested function or lambda does not make the outer one a generator.
def outer():
    def inner():
        yield 1

    return 2


reveal_type(outer())


# Arguments are still checked: the constraint holds once the generator runs.
class Empty:
    pass


def names(people):
    yield people.first
    yield people.last


names(Empty())
