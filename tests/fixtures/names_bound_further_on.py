"""Bodies that use what the module binds further on, each in a way that fails whenever it runs."""


class First:
    def read(self, given):
        return Later(given).joined  # error

    def through_a_name(self, given):
        made = Later(given)
        print(made)
        return made.joined  # error

    def called_wrongly(self):
        return Later(1, 2, 3)  # error

    def missing_argument(self):
        return Later()  # error

    def of_the_class(self):
        return Later.nothing  # error

    def in_a_comprehension(self, rows):
        return [Later(row).joined for row in rows]  # error

    def of_a_module(self):
        return js.dumpz(1)  # error

    def of_a_function(self):
        return text(1).uper()  # error

    def of_an_object(self):
        return shared.joined  # error

    def nested(self):
        def inner(value):
            return Later(value).joined  # error

        return inner

    def of_a_method(self, given):
        return Later(given).name().uper()  # error


def plain():
    return Later(1).joined  # error


class Later:
    kind = "later"

    def __init__(self, given):
        self.given = given

    def join(self):
        return self

    def name(self):
        return "later"


import json as js


def text(value):
    return "text"


shared = Later(1)
