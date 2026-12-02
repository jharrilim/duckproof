# Python 2 that parses as Python 3.14, which reads `except IOError, e:` as catching the tuple
# `(IOError, e)`, reading `e`. Python 2 means `except IOError as e:`, and the file is read so.
import os


def save(path, data):
    try:
        handle = open(path, "w")
    except IOError, e:
        return str(e)
    try:
        handle.write(data)
    except IOError, e:
        return str(e)
    return os.path.getsize(pth)         # error: `pth` is not defined
