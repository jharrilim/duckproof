# A coroutine function of the project awaited where it is called (`await f(x)`) runs then, as
# a call does, and what it returns is what the `await` gives; what fails in it fails the call.
# A coroutine not awaited where it is made runs at a time not known: it is left to code not
# followed, as before. `async with` enters and leaves with `__aenter__` and `__aexit__`,
# awaited, and checks its body; `async for` and an `async for` clause of a comprehension check
# their bodies with what they go through not known. Before, every `await` gave what was not
# known, and the bodies of `async with` and `async for` were not checked.
import asyncio


class Repo(object):
    def __init__(self):
        self.rows = []

    async def add(self, row):
        self.rows.append(row)
        return len(self.rows)

    async def first(self):
        await self.add("x")
        return self.rows[0]

    async def broken(self):
        return self.missing


class Session(object):
    def __init__(self):
        self.open = False

    async def __aenter__(self):
        self.open = True
        return self

    async def __aexit__(self, kind, value, tb):
        self.open = False


async def main(source):
    repo = Repo()
    reveal_type(await repo.add(1))
    reveal_type(await repo.first())
    await repo.broken()
    await repo.add()
    pending = repo.add(2)
    reveal_type(pending)
    reveal_type(await asyncio.sleep(0))

    session = Session()
    async with session as s:
        reveal_type(s.open)
        s.querry
    reveal_type(session.open)

    async for row in source:
        reveal_type(row)
    reveal_type([row async for row in source])


asyncio.run(main([]))
