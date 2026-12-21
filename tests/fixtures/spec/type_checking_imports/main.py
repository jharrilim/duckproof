# `typing.TYPE_CHECKING` is false when a program runs (Library Reference, `typing`), so what it
# guards does not run: a module imported only there is not imported (5.3), and is not in the middle
# of being imported when another imports from it.
import typing
import typing as t
from typing import TYPE_CHECKING
from typing import TYPE_CHECKING as CHECKING

import parts
from parts.app import App, get_app

if TYPE_CHECKING:
    which = "checking"
else:
    which = "running"

if not t.TYPE_CHECKING:
    other = "running"

reveal_type(TYPE_CHECKING)  # expect: Literal[False]
reveal_type(CHECKING)  # expect: Literal[False]
reveal_type(typing.TYPE_CHECKING)  # expect: Literal[False]
reveal_type(which)  # expect: Literal["running"]
reveal_type(other)  # expect: Literal["running"]
reveal_type(parts.order)  # expect: Literal["buffer app"]
reveal_type(get_app().run(1))  # expect: Literal[1]
reveal_type(App().buffer.text())  # expect: Literal["text"]
reveal_type(App().buffer.kind)  # expect: Literal["app"]
