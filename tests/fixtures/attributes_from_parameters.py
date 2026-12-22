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
