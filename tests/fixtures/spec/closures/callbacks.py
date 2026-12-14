# Code that calls back what it is handed: it is not written inside the functions that make the
# closures, so their free names are not its own.


def call_back(fn, *args, **kwargs):
    return fn(*args, **kwargs)


def call_twice(fn):
    fn()
    return fn()
