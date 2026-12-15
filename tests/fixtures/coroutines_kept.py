# Coroutines kept, made in loops, awaited twice, and run by code that is handed them: what is
# known of them afterwards is what Python has (6.4, 8.9.1). Awaiting one a second time raises
# `RuntimeError`, and runs none of its body.
import asyncio


class Counter(object):
    def __init__(self):
        self.n = 0
        self.last = None

    async def add(self, by):
        self.n = self.n + by
        self.last = by
        return self.n


async def twice():
    counter = Counter()
    made = counter.add(1)
    await made
    try:
        await made
        second = "ran"
    except RuntimeError:
        second = "raised"
    reveal_type(second)
    reveal_type(counter.n)


async def one_on_some_paths(flag):
    counter = Counter()
    made = counter.add(1)
    if flag:
        await made
    reveal_type(counter.n)
    try:
        await made
    except RuntimeError:
        pass
    reveal_type(counter.n)


async def kept_in_a_list():
    counter = Counter()
    made = [counter.add(step) for step in range(3)]
    reveal_type(counter.n)
    for one in made:
        await one
    reveal_type(counter.n)
    reveal_type(counter.last)


async def made_in_a_loop():
    counter = Counter()
    pending = None
    for step in (1, 2):
        if pending is not None:
            await pending
        pending = counter.add(step)
    reveal_type(counter.last)
    await pending
    reveal_type(counter.last)


async def handed_on():
    counter = Counter()
    task = asyncio.create_task(counter.add(5))
    reveal_type(counter.n)
    await task
    reveal_type(counter.n)
    await asyncio.gather(counter.add(1), counter.add(2))
    reveal_type(counter.n)


async def closed():
    counter = Counter()
    made = counter.add(1)
    made.close()
    try:
        await made
    except RuntimeError:
        counter.last = "closed"
    reveal_type(counter.n)
    reveal_type(counter.last)


async def main():
    await twice()
    await one_on_some_paths(True)
    await one_on_some_paths(False)
    await kept_in_a_list()
    await made_in_a_loop()
    await handed_on()
    await closed()


asyncio.run(main())
