# A call that cannot take its arguments raises `TypeError` (6.3.4), and a handler for it, or for
# `Exception`, or a bare `except:`, catches it: the code goes on, and is not proven wrong. It is
# still a mistake in the code, which such a handler is rarely there for: a warning.
import logging
from pathlib import Path

logger = logging.getLogger(__name__)


def helper(a):
    return a


def load_settings(path: Path):
    try:
        return path.read_text(encodng="utf-8")
    except Exception:
        logger.warning("could not load %s", path)
        return ""


def caught_type_error():
    try:
        helper(1, 2)
    except TypeError:
        return None


def bare():
    try:
        helper()
    except:  # noqa: E722
        pass


def caught_otherwise():
    # A handler for something else: the call fails, an error.
    try:
        helper(a=1, b=2)
    except KeyError:
        pass
