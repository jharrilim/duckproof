# What a method stores on its object from an annotated parameter, worked out as the parameter is
# declared: `out or sys.stdout`, a default put in its place, a conditional. Other methods find it so.
import io
import sys
from typing import Optional, TextIO


class Report:
    def __init__(
        self,
        out: Optional[TextIO] = None,
        stream: Optional[TextIO] = None,
        prompt: "bool | str" = False,
        name: str = "",
    ):
        self.out = out or sys.stdout
        if stream is None:
            stream = io.StringIO()
        self.stream = stream
        if prompt is True:
            text: Optional[str] = name
        elif prompt is False:
            text = None
        else:
            text = prompt
        self.text = text
        self.size = len(name) if name else 0

    def show(self):
        reveal_type(self.out)
        reveal_type(self.stream)
        reveal_type(self.text)
        reveal_type(self.size)
        self.out.write("a", "b")
        self.stream.write("a", "b")
        if self.text is not None:
            self.text.upper(1)


def needs_text(text: str):
    return text


def asks(report: Report):
    if report.text is not None:
        needs_text(report.text)


class Unannotated:
    def __init__(self, out=None):
        self.out = out or sys.stdout

    def show(self):
        reveal_type(self.out)
        self.out.write("a", "b")


class Channel:
    def send(self, data: bytes) -> None:
        pass


class SecureChannel(Channel):
    def handshake(self) -> None:
        pass


class Connection:
    def __init__(self, channel: Channel):
        self.channel = channel

    def push(self):
        reveal_type(self.channel)
        self.channel.send(b"", b"")


# Only declares what the attribute holds here (7.2.2): what `Connection.__init__` stores is still
# what a `Connection` holds.
class SecureConnection(Connection):
    def __init__(self, channel: SecureChannel):
        self.channel: SecureChannel
        super().__init__(channel)

    def secure(self):
        reveal_type(self.channel)
        self.channel.handshake(1)


class Item:
    pass


# What `item._channel = None` sets is set on that `Item` (3.3.2), not on a `Recorder`.
def teardown(item: Item):
    item._channel = None


class Recorder:
    def __init__(self, channel: Channel):
        self._channel = channel

    def record(self):
        reveal_type(self._channel)
        self._channel.send(b"", b"")


# Set on an object nothing is known of, which may be a `Keeper`: what `kept` holds is not known.
def forget(anything):
    anything.kept = None


class Keeper:
    def __init__(self, channel: Channel):
        self.kept = channel

    def use(self):
        reveal_type(self.kept)
        self.kept.send(b"", b"")


# What `Printer.out` holds is worked out from what `Console.stream` holds, which is known only
# once `Console.__init__`, defined after it, has been gone through.
class Printer:
    def __init__(self, console: "Console"):
        self.out = console.stream or sys.stderr

    def show(self):
        reveal_type(self.out)
        self.out.write("a", "b")


class Console:
    def __init__(self, stream: Optional[TextIO] = None):
        self.stream = stream or sys.stdout
