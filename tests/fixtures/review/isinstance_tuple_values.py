# `isinstance(value, classinfo)` where `classinfo` is a tuple of classes held as a value: one
# joined from two paths, as django's `six.string_types` is (`(str,)` on Python 3, `(basestring,)`
# on Python 2, since the checker keeps both open), or one handed in. Before, such a tuple was
# decided only when written out, or bound once at the top of the module, and Python 2's
# `basestring` was no class at all: `isinstance(("a", "b"), six.string_types)` was not known,
# and django's `select_template` was taken to format a tuple with one `%r`, and fail.
# `basestring` is every string's class on Python 2, and nothing else's: here it is `str`.
import sys

if sys.version_info[0] == 3:
    string_types = (str,)
else:
    string_types = (basestring,)


def classes(given):
    return isinstance(("a", "b"), given)


reveal_type(isinstance(("a", "b"), string_types))  # Literal[False]
reveal_type(isinstance("a", string_types))  # Literal[True]
reveal_type(classes((str, int)))  # Literal[False]
reveal_type(classes((tuple,)))  # Literal[True]
