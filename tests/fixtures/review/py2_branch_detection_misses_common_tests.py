# Code on a path only Python 2 takes is left alone (hir/src/names.rs `false_on_py3`,
# `true_on_py3`, `major_version_test`), but the commonest spellings of the test are not
# recognised, so the Python 2 branch gets standard-library warnings:
#   - `sys.version_info < (3, 0)` / `>= (3, 0)`: `major_version_test` gives up on any tuple
#     starting with 3 that is longer than one item, though `(3, 0)` and `(3, 0, 0)` are below
#     or equal to every Python 3 version;
#   - `sys.version_info[:2] < (3, 0)`, `sys.hexversion < 0x03000000`, `bytes is str`;
#   - a flag computed from the version under another name than `PY2`/`PY3`
#     (requests' `is_py2`, `PY3K`, `IS_PY2`).
#
# was: warnings at lines 22, 23, 30, 33, 36, 39, 42, 45 (import::missing-name or
#          type::missing-attribute "rests on typeshed's stubs").
# Python:  runs without raising on Python 3 (those branches are not taken).
import string
import sys

_ver = sys.version_info
is_py2 = _ver[0] == 2
PY3K = sys.version_info >= (3,)

if sys.version_info < (3, 0):
    from urllib import quote
    letters = string.letters
else:
    from urllib.parse import quote

if sys.version_info >= (3, 0):
    text_type = str
else:
    from urllib import unquote

if sys.version_info[:2] < (3, 0):
    from urllib import urlencode

if is_py2:
    from urllib import quote_plus

if not PY3K:
    table = string.maketrans("a", "b")

if bytes is str:
    lower = string.lowercase

if sys.hexversion < 0x03000000:
    upper = string.uppercase
