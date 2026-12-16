# What is reached under a name, or through an object, that a body does not know (3.1, 3.3.2, 3.3.8). A
# function body is checked on its own too, where what the names around it hold is not known: an
# object put in one of those is changed through it all the same, and an attribute set under a name
# not known may be found before the method of that name.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.

import asyncio


class Thing:
    def show(self):
        return 1


registry = []
table = {}
seen = set()
holder = Thing()


def given(function, *args):
    for name in (registry, table, seen):
        name.clear()
    function(*args)


# An object put in one that was there before is changed through it.
def by_append():
    thing = Thing()
    registry.append(thing)
    thing.held = 1
    registry[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_append)


def by_insert():
    thing = Thing()
    registry.insert(0, thing)
    thing.held = 1
    registry[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_insert)


def by_extend():
    thing = Thing()
    registry.extend([thing])
    thing.held = 1
    registry[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_extend)


def by_slice():
    thing = Thing()
    registry[:] = [thing]
    thing.held = 1
    registry[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_slice)


def under_a_key():
    thing = Thing()
    table["a"] = thing
    thing.held = 1
    table["a"].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(under_a_key)


def by_setdefault():
    thing = Thing()
    table.setdefault("a", thing)
    thing.held = 1
    table["a"].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_setdefault)


def by_update():
    thing = Thing()
    table.update(a=thing)
    thing.held = 1
    table["a"].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_update)


def in_a_set():
    thing = Thing()
    seen.add(thing)
    thing.held = 1
    for each in seen:
        each.held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(in_a_set)


def as_an_attribute():
    thing = Thing()
    holder.thing = thing
    thing.held = 1
    holder.thing.held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(as_an_attribute)


def in_a_list_there():
    thing = Thing()
    holder.things = [thing]
    thing.held = 1
    holder.things[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(in_a_list_there)


def by_setattr():
    thing = Thing()
    setattr(holder, "thing", thing)
    thing.held = 1
    holder.thing.held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(by_setattr)


def on_a_function():
    thing = Thing()
    by_append.thing = thing
    thing.held = 1
    by_append.thing.held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(on_a_function)


def in_an_argument(box):
    thing = Thing()
    box.append(thing)
    thing.held = 1
    box[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(in_an_argument, [])


def in_a_list_of_its_own():
    thing = Thing()
    mine = []
    mine.append(thing)
    thing.held = 1
    mine[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(in_a_list_of_its_own)


# What an operator gives may hold its operands, or what is in them (6.7, 3.3.8).
def added_to_one_not_known(some):
    thing = Thing()
    both = some + [thing]
    thing.held = 1
    both[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(added_to_one_not_known, [])


def one_not_known_added(some):
    thing = Thing()
    both = [thing] + some
    thing.held = 1
    both[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(one_not_known_added, [])


def added_in_place(some):
    thing = Thing()
    some += [thing]
    thing.held = 1
    some[0].held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(added_in_place, [])


def joined_with_a_set(some):
    thing = Thing()
    both = {thing} | some
    thing.held = 1
    for each in both:
        each.held = "a"
    reveal_type(thing.held)  # expect: Literal["a"]


given(joined_with_a_set, set())


# The operands are as they were.
def operands(some):
    mine = [1]
    mine + some
    reveal_type(mine)  # expect: list[Literal[1]]


given(operands, [2])


# --- An attribute of the object is found before a method of its class (3.3.2).

def set_by_setattr(name):
    thing = Thing()
    setattr(thing, name, lambda given: given)
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_by_setattr("show")


def set_through_dict(name):
    thing = Thing()
    thing.__dict__[name] = lambda given: given
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_through_dict("show")


def set_through_vars(name):
    thing = Thing()
    vars(thing)[name] = lambda given: given
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_through_vars("show")


def set_by_update(name):
    thing = Thing()
    thing.__dict__.update({name: lambda given: given})
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_by_update("show")


def set_through_object(name):
    thing = Thing()
    object.__setattr__(thing, name, lambda given: given)
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_through_object("show")


def set_elsewhere(change):
    thing = Thing()
    change(thing)
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_elsewhere(lambda thing: setattr(thing, "show", lambda given: given))


def set_after(use):
    thing = Thing()
    use(thing)
    thing.show = lambda given: given
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


set_after(id)


def read_first(name):
    thing = Thing()
    setattr(thing, name, lambda given: given)
    show = thing.show
    reveal_type(show(5))  # expect: Literal[5]
    result = thing.show(5)
    reveal_type(result)  # expect: Literal[5]


read_first("show")


def what_it_gives(name):
    thing = Thing()
    setattr(thing, name, lambda: "a")
    result = thing.show()
    joined = result + "b"
    reveal_type(joined)  # expect: Literal["ab"]


what_it_gives("show")


# Nor is what awaiting a coroutine gives what the class's method returns.
class Later:
    async def show(self):
        return 1


async def five():
    return 5


async def awaited(name):
    thing = Later()
    setattr(thing, name, five)
    reveal_type(await thing.show())  # expect: Literal[5]
    made = thing.show()
    reveal_type(await made)  # expect: Literal[5]


asyncio.run(awaited("show"))
