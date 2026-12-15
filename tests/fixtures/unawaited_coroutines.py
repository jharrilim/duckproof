# Calling a coroutine function (`async def`) makes a coroutine and runs none of its body
# (8.9.1). A statement that only does that drops the coroutine, so nothing can await it: likely a
# missing `await`. What is kept, or handed to something that may run it, is left alone. A value
# that certainly cannot be awaited raises `TypeError` where it is (6.4).
import asyncio
from abc import ABC, abstractmethod

tasks = []


async def save(row):
    return {"row": row}


def plain(row):
    return row


async def numbers():
    yield 1


class Store(ABC):
    @abstractmethod
    async def write(self, row): ...

    async def write_twice(self, row):
        self.write(row)  # dropped, but what `abstractmethod` gives back is not known
        self.write_twice(row)
        await self.write(row)

    def flush(self):
        self.count()  # one of those it may be is a plain method

    async def count(self):
        return 1


class Memory(Store):
    async def write(self, row):
        self.row = row

    def count(self):
        return 2


def keep(coroutine):
    tasks.append(coroutine)
    return coroutine


def start(row):
    return save(row)


async def dropped(flag):
    save(1)
    Memory().write(1)
    asyncio.sleep(1)
    later(1)
    if flag:
        save(2)


async def not_dropped(flag):
    await save(1)
    kept = save(2)
    asyncio.create_task(save(3))
    await asyncio.gather(save(4), save(5))
    keep(save(6))
    (save if flag else plain)(7)
    return kept


async def later(row):
    return row


# The `await` is missing: a coroutine has nothing of what its body returns.
async def used_as_its_result():
    data = save(1)
    data.get("row")
    for key in data:
        print(key)


async def not_awaitable():
    await plain(1)
    await numbers()
    await save


async def broken(row):
    return row.missing


async def fails_where_it_is_awaited():
    made = broken(None)
    reveal_type(made)
    await made


reveal_type(asyncio.run(save(8)))
asyncio.run(not_dropped(True))
