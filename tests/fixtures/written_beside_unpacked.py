# A call that unpacks something not known (`f(*args, key=1)`) still fails where what is
# written out fails whatever that is (6.3.4): a keyword written out that names no parameter,
# when the function takes no `**kwargs`, and more positional arguments written out than it
# takes, when it takes no `*args`. Before, any unpacking of a value not known made the whole
# call one of code not followed. Found in redis's exceptions (`super().__init__(*args,
# status_code=...)`).
def target(*args, status_code=None):
    return args


def two(a, b=1):
    return a


def open_ended(a, **options):
    return options


def positional_only(a, /, b=1):
    return a


def caller(*args, **kwargs):
    target(*args, status_code=1, colour=1)  # error: `target` takes no `colour`
    two(*args, colour=1)  # error: `two` takes no `colour`
    two(**kwargs, colour=1)  # error: `two` takes no `colour`
    two(1, *args, 2, 3)  # error: at least three positional arguments, `two` takes two
    positional_only(*args, a=1)  # error: `a` cannot be passed by keyword
    return args


# What the unpacking may make fit is not reported: it may pass nothing, or `b`.
def quiet(*args, **kwargs):
    two(*args, b=2)
    two(1, *args)
    two(**kwargs)
    open_ended(*args, colour=1)
    target(*args, 1, 2, 3)
    two(1, 2, *args)
    return args


class Failure(Exception):
    def __init__(self, *args, status_code=None):
        super().__init__(*args)
        self.status_code = status_code


class Timeout(Failure):
    def __init__(self, *args, status_code=None):
        # Checked for every class that inherits from this one, as a call through `self`.
        super().__init__(*args, status_code=status_code, colour=1)  # error: takes no `colour`


class Bag:
    def put(self, item):
        return item

    def fill(self, *items):
        self.put(*items, colour=1)  # error: `put` takes no `colour`
