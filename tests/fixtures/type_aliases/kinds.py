# Type aliases (typing spec, "Type aliases"; PEP 613; PEP 695): a module-level name given a type,
# however it is written, means that type in an annotation.
import logging
from typing import Any, Optional, TypeAlias, Union


class Channel:
    def send(self, data: bytes) -> None:
        pass


LoggerLike = logging.Logger | logging.LoggerAdapter[Any]
Either = Union[Channel, int]
Maybe = Optional[Channel]
Explicit: TypeAlias = Channel
Quoted = "Channel"
type Soft = Channel | None

if len(__name__) > 100:
    Branch = list[Channel]
else:
    Branch = list[Channel]

# Given a type, and then something else: not an alias.
Changed = Optional[Channel]
Changed = 3
