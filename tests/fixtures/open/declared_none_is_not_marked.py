# A value taken on trust from an annotation is marked "declared", so that what follows from it is
# a warning. `None` is never marked (`Ty::declared` returns it unchanged), so a `None` that rests
# on an annotation is treated as proven: reading from it is an ERROR and the type has no note.
import sys


class Source:
    def open(self):
        return None                   # the default; subclasses return a real handle


class FileSource(Source):
    def open(self):
        return sys


def pick(depth=3) -> Source:
    if depth == 0:
        return FileSource()           # a subclass instance: the annotation is true
    return pick(depth - 1)            # recursion: past three levels the call gives the declared `Source`


source = pick(5)
reveal_type(source)                   # pycheck: `Source`, with the declared note.  Python: FileSource
handle = source.open()
reveal_type(handle)                   # pycheck: `None`, NO declared note.  Python: module
handle.argv                           # pycheck: error[type::missing-attribute] `None` has no attribute `argv` (an error, not a warning).  Python: fine


def find(depth) -> None:              # an annotation that is simply wrong
    if depth == 0:
        return sys
    return find(depth - 1)


found = find(10)
reveal_type(found)                    # pycheck: `None`, NO declared note.  Python: module
found.argv                            # pycheck: error[type::missing-attribute] (an error, not a warning).  Python: fine
