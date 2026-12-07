# `del` of a variable unbinds it: a function's variable read afterwards raises
# `UnboundLocalError`, and one deleted on some paths may. `del` of an item or a slice takes it
# out of a list or dict, keeping what is known of the rest, and of an attribute takes it off
# the object. A tuple or list of targets is each, left to right. Before, `del` of a variable
# or a slice was not modelled, and what it named became `Unknown`.


def read_after(flag):
    value = 1
    del value
    return value


def maybe(flag):
    value = 1
    if flag:
        del value
    return value


def twice():
    value = 1
    del value
    del value


class Holder(object):
    def helper():
        return 1

    made = helper()
    del helper


Holder.helper
reveal_type(Holder.made)

numbers = [1, "two", 3.0, 4, 5]
del numbers[0]
reveal_type(numbers[0])
del numbers[1:3]
reveal_type(numbers[1])
del numbers[::0]

table = {"a": 1, "b": "x"}
del table["a"]
reveal_type(table["b"])

first, second = 1, 2
del (first, second)
