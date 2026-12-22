# Coroutine functions and `await` (8.9.1, 6.4, 3.4.2). Calling a function defined with `async def`
# runs none of its body: it gives a coroutine object, which holds the function and what it was
# given. The body runs where the coroutine is awaited, and `await` gives what it returns. One that
# is never awaited never runs. A coroutine can be awaited once.
import asyncio


log = []


async def double(x):
    log.append(x)
    return x * 2


class Repo:
    def __init__(self):
        self.rows = []

    async def add(self, row, times=1):
        self.rows = self.rows + [row]
        return times

    def later(self):
        return self.add("later")

    async def both(self, a, b):
        first = self.add(a)
        second = self.add(b)
        return (await first, await second)


async def made_then_awaited():
    log.clear()
    made = double(3)
    reveal_type(len(log))  # expect: Literal[0]
    reveal_type(await made)  # expect: Literal[6]
    reveal_type(len(log))  # expect: Literal[1]


async def awaited_where_it_is_made():
    reveal_type(await double(4))  # expect: Literal[8]


async def never_awaited():
    repo = Repo()
    made = repo.add("x")
    reveal_type(len(repo.rows))  # expect: Literal[0]
    made.close()
    reveal_type(len(repo.rows))  # expect: Literal[0]


async def a_method():
    repo = Repo()
    made = repo.add("x", times=3)
    reveal_type(await made)  # expect: Literal[3]
    reveal_type(repo.rows[0])  # expect: Literal["x"]


async def given_back_by_a_function():
    repo = Repo()
    reveal_type(await repo.later())  # expect: Literal[1]
    reveal_type(repo.rows[0])  # expect: Literal["later"]


async def in_the_order_awaited():
    repo = Repo()
    first = repo.add("a")
    second = repo.add("b")
    await second
    reveal_type(repo.rows[0])  # expect: Literal["b"]
    await first
    reveal_type(repo.rows[1])  # expect: Literal["a"]
    reveal_type(await repo.both(1, 2))  # expect: tuple[Literal[1], Literal[1]]


# The arguments are worked out where the call is, not where it is awaited.
async def arguments_as_they_were():
    x = 1
    made = double(x)
    x = 5
    reveal_type(await made)  # expect: Literal[2]
    reveal_type(x)  # expect: Literal[5]


async def one_of_two(flag):
    made = double(1) if flag else double("a")
    return await made


async def held_by_an_object():
    repo = Repo()
    repo.pending = double(7)
    reveal_type(await repo.pending)  # expect: Literal[14]


# It is an object, so it is true, whatever its body would give.
async def false_one():
    return False


async def true_without_await():
    made = false_one()
    reveal_type("yes" if made else "no")  # expect: Literal["yes"]
    reveal_type("yes" if await made else "no")  # expect: Literal["no"]
    reveal_type(made is None)  # expect: Literal[False]


# It is no `str`, `list` or number, whatever its body would give.
async def rows():
    return [1, 2]


async def what_it_lacks():
    made = rows()
    try:
        made[0]
        subscripted = "fine"
    except TypeError:
        subscripted = "raises"
    reveal_type(subscripted)  # expect: Literal["raises"]
    try:
        for _ in made:
            pass
        looped = "fine"
    except TypeError:
        looped = "raises"
    reveal_type(looped)  # expect: Literal["raises"]
    try:
        made.append(3)
        appended = "fine"
    except AttributeError:
        appended = "raises"
    reveal_type(appended)  # expect: Literal["raises"]
    try:
        made()
        called = "fine"
    except TypeError:
        called = "raises"
    reveal_type(called)  # expect: Literal["raises"]
    reveal_type(len(await made))  # expect: Literal[2]


async def raises():
    raise KeyError("x")


async def raises_where_awaited():
    made = raises()
    reached = "made"
    try:
        await made
        reached = "awaited"
    except KeyError:
        reveal_type(reached)  # expect: Literal["made"]


# `async def` with `yield` is another thing: calling it gives an asynchronous generator (8.9.1),
# which cannot be awaited.
async def numbers():
    yield 1


async def not_awaitable():
    try:
        await numbers()
        awaited = "fine"
    except TypeError:
        awaited = "raises"
    reveal_type(awaited)  # expect: Literal["raises"]


async def main():
    await made_then_awaited()
    await awaited_where_it_is_made()
    await never_awaited()
    await a_method()
    await given_back_by_a_function()
    await in_the_order_awaited()
    await arguments_as_they_were()
    reveal_type(await one_of_two(True))  # expect: Literal[2]
    reveal_type(await one_of_two(False))  # expect: Literal["aa"]
    await held_by_an_object()
    await true_without_await()
    await what_it_lacks()
    await raises_where_awaited()
    await not_awaitable()


asyncio.run(main())


# `inspect.iscoroutinefunction`: whether a function was written `async def`, unless it is
# marked to be taken as one (Library Reference, `inspect`). A method bound to an object is its
# function's.
import inspect


def written_plain():
    return 1


async def written_async():
    return 1


def marked_async():
    return 1


marked_async = inspect.markcoroutinefunction(marked_async)


class Handler:
    async def handle(self):
        return 1

    def close(self):
        return 1


reveal_type(inspect.iscoroutinefunction(written_plain))  # expect: Literal[False]
reveal_type(inspect.iscoroutinefunction(written_async))  # expect: Literal[True]
reveal_type(asyncio.iscoroutinefunction(written_async))  # expect: Literal[True]
reveal_type(inspect.iscoroutinefunction(Handler().handle))  # expect: Literal[True]
reveal_type(inspect.iscoroutinefunction(Handler.close))  # expect: Literal[False]
reveal_type(inspect.iscoroutinefunction(marked_async))  # expect: Literal[True]


# A decorator choosing its wrapper by it gives the one Python chooses.
def traced(func):
    if inspect.iscoroutinefunction(func):
        async def async_wrapper(*args, **kwargs):
            return await func(*args, **kwargs)

        return async_wrapper

    def wrapper(*args, **kwargs):
        return func(*args, **kwargs)

    return wrapper


@traced
def traced_plain(value):
    return value


reveal_type(traced_plain(3))  # expect: Literal[3]
