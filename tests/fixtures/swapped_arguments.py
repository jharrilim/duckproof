# Two arguments each named after the parameter the other is passed as: likely swapped. Nothing
# goes wrong that can be shown, so a warning.


def has_keywords(func, sigspec=None):
    return sigspec is not None


def check(func, sigspec):
    has_keywords(sigspec, func)
    # In order, by keyword, or only one of them named after another parameter: nothing.
    has_keywords(func, sigspec)
    has_keywords(sigspec=func, func=sigspec)
    has_keywords(sigspec, None)


# A pair that names two ends of one relation is often passed either way on purpose: to undo,
# or for the mirror image.
def rename(old_model, new_model):
    return new_model


def rename_backward(old_model, new_model):
    return rename(new_model, old_model)


class Field:
    def __init__(self, name, value):
        self.name = name
        self.value = value

    def wrap(self, name, value):
        return (name, value)

    # `self.wrap` here is the class's own method, or a subclass's.
    def run(self):
        return self.wrap(self.value, self.name)

    # Asked for once, `self.wrap` is remembered: a loop's second pass reads it again.
    def run_all(self, pairs):
        for name, value in pairs:
            self.wrap(value, name)

    @classmethod
    def find(cls, name, value):
        return name

    @staticmethod
    def pair(name, value):
        return name

    def look(self, name, value):
        self.find(value, name)
        self.pair(value, name)


def make(name, value):
    return Field(value, name)
