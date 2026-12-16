# A class of the standard library whose stub inherits from one imported from another stub
# (`class Event(_LoopBoundMixin)`): its metaclass is the most derived of its bases' (3.3.3.3), which
# are followed to where they are defined. With none, calling the class makes an object of it.
import asyncio
import enum
import signal

event = asyncio.Event()
reveal_type(event)
event.is_sett()
reveal_type(asyncio.Queue(3))


async def wait(event: asyncio.Event, lock: asyncio.Lock):
    event.wait()
    async with lock:
        await event.wait()


# A metaclass decides what calling these gives.
reveal_type(signal.Signals(2))
reveal_type(enum.Enum("Color", "RED"))
