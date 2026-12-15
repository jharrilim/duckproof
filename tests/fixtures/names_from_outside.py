# Names something outside the project may provide, as IPython adds `get_ipython` to the builtins
# (4.2.2). Reading one that is not there raises `NameError`, so where a read has succeeded the name
# is there, and what comes after it on that path may read it (8.4). Code ready for a name not to
# be there says that it may be: nothing binding it is not proven to be a mistake.
#
# "fine" never raises, whether the names are provided or not; "maybe" does where they are not.
import builtins
import sys
from contextlib import suppress


def fine_after_the_handler_left():
    try:
        provided
    except NameError:
        return False
    return provided()


def fine_in_else():
    try:
        provided
    except NameError:
        return False
    else:
        return provided()


def fine_after_raise():
    try:
        found = provided
    except (NameError, AttributeError):
        raise RuntimeError("not there")
    return found() and provided()


def fine_in_a_loop():
    for _ in range(2):
        try:
            provided
        except NameError:
            continue
        provided()


def fine_under_a_broad_handler():
    try:
        only_here
    except Exception:
        return None
    return only_here()


def fine_in_a_function_defined_there():
    try:
        provided
    except NameError:
        return None

    def later():
        return provided()

    return later()


def fine_after_asking_the_builtins():
    if hasattr(builtins, "asked_for"):
        asked_for()
    if not hasattr(builtins, "asked_for"):
        return None
    return asked_for()


def fine_in_an_and():
    return hasattr(builtins, "asked_for") and asked_for()


def fine_in_a_conditional():
    return asked_for() if hasattr(builtins, "asked_for") else None


def fine_with_finally():
    try:
        provided
    except NameError:
        return None
    finally:
        len("")
    return provided()


def there():
    try:
        provided
        return True
    except NameError:
        return False


def maybe_tested_elsewhere():
    if there():
        return provided()
    return None


def maybe_the_handler_goes_on():
    try:
        provided
    except NameError:
        pass
    return provided()


def maybe_after_suppress():
    with suppress(NameError):
        provided
    return provided()


def maybe_read_on_one_path(flag=False):
    try:
        if flag:
            provided
    except NameError:
        return None
    return provided()


def maybe_not_asked_first():
    return asked_for()


# Nothing is ready for these not to be there: nothing binds them, which is an error. That a
# handler for anything is around one read says nothing of the name elsewhere.
def wrong():
    return mispelled()


def wrong_elsewhere():
    return only_here()


def wrong_in_the_handler():
    try:
        len("")
    except ValueError:
        return mispelled
