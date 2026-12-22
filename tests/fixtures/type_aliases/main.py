import logging

import kinds
from kinds import Branch, Changed, Either, LoggerLike, Maybe, Quoted, Soft


def use(log: LoggerLike, either: Either, maybe: Maybe, quoted: Quoted, soft: Soft, branch: Branch):
    reveal_type(log)
    reveal_type(either)
    reveal_type(maybe)
    reveal_type(quoted)
    reveal_type(soft)
    reveal_type(branch)
    quoted.send(b"", b"")


def through_module(explicit: kinds.Explicit, either: "kinds.Either"):
    reveal_type(explicit)
    reveal_type(either)


def not_an_alias(changed: Changed):
    reveal_type(changed)


class Server:
    def __init__(self, logger: LoggerLike | None = None):
        if logger is None:
            logger = logging.getLogger("server")
        self.logger = logger

    def start(self):
        reveal_type(self.logger)
        self.logger.setLevel()

