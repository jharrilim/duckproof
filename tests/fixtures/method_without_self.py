# A method is called with its object as the first positional argument (3.2, "Instance methods"):
# one written with only `*args` finds it there, and one written with no parameters takes no call.
class A:
    def rest(*args, **kwargs):
        return len(args)

    async def later(*args):
        return args

    def none():
        return 1


a = A()
a.rest(1, 2)
a.rest(1, b=2)


def through(a: A):
    a.rest(1)
    a.later(1)
    a.none()


# `rest` was handed `a` in `args`, and is not followed there: `a` may have another `none` by now.
a.none()
A().none()
