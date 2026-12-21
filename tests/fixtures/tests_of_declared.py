# What a test leaves of a value declared to be one of several things.
import typing
from typing import Optional, Union, overload

from unseen import fetch


class Headers(typing.MutableMapping[str, str]):
    def __init__(self, headers: "Optional[Union[Headers, dict[str, str]]]" = None):
        self.held = []
        # `None` is an instance of no abstract class of the project.
        if isinstance(headers, Headers):
            self.held = list(headers.held)


Headers(None)
Headers()


class Message:
    id: int


class Sized:
    id: int

    def __len__(self):
        return fetch()


def left_of_and(message: Optional[Message], sized: Optional[Sized]):
    # A `Message` is always true, so what is left is `None`.
    number: Optional[int] = message and message.id
    reveal_type(message and message.id)
    # A `Sized` may be empty.
    other: Optional[int] = sized and sized.id
    return number, other


class Reads:
    def __init__(self, function):
        self.function = function

    def __get__(self, instance, owner):
        return self.function(instance)


class Context:
    @Reads
    def user(self) -> Optional[Message]:
        return fetch()

    # What reading it gives, not the descriptor.
    author: Optional[Message] = user
    wrong: Optional[Message] = 3


@overload
def parse(text: None) -> None: ...
@overload
def parse(text: str) -> Message: ...
def parse(text: Optional[str]) -> Optional[Message]:
    return fetch(text)


def wants(message: Message):
    return message


# Which of them it gives is for the overloads to say.
wants(parse("a"))
