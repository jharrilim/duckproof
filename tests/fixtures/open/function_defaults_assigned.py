# A function's `__defaults__` can be assigned; the checker still requires the arguments.
def area(width, height):
    return width * height


area.__defaults__ = (2, 3)
print(area())                         # pycheck: error[type::missing-argument] `area` is missing required argument(s): `width`, `height`.  Python: prints 6


def call(function):
    return function()


print(call(area))                     # pycheck: error[type::duck-constraint] ... it is called without `width`, which it requires.  Python: prints 6
