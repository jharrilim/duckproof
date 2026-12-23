# A dict or set may not change size while a loop goes through it (Library Reference, "Mapping
# Types" and "Set Types"; data model, "Iterator Types"): the loop's next step raises `RuntimeError`.
# Putting a new value under a key the dict holds changes nothing; going through a copy is safe; a
# list raises nothing, but the loop goes by position.


def drop_private(settings):
    try:
        for key in settings:
            if key.startswith("_"):
                del settings[key]
        return "done"
    except RuntimeError:
        return "raised"


def drop_from_copy(settings):
    for key in list(settings):
        if key.startswith("_"):
            del settings[key]
    return len(settings)


def rescale(weights):
    for key, value in weights.items():
        weights[key] = value * 2
    return weights["a"]


def add_key(table):
    try:
        for key in table:
            table["new"] = 0
        return "done"
    except RuntimeError:
        return "raised"


def grow_set(seen):
    try:
        for item in seen:
            seen.add(item + 10)
        return "done"
    except RuntimeError:
        return "raised"


def drop_negatives(items):
    for item in items:
        if item < 0:
            items.remove(item)
    return items


reveal_type(drop_private({"_token": "x", "name": "y"}))  # expect: Literal["raised"]
reveal_type(drop_from_copy({"_token": "x", "name": "y"}))  # expect: Literal[1]
reveal_type(rescale({"a": 1, "b": 2}))  # expect: Literal[2]
reveal_type(add_key({"a": 1}))  # expect: Literal["raised"]
reveal_type(grow_set({1}))  # expect: Literal["raised"]
reveal_type(drop_negatives([-1, -2, 3]))  # expect: list[int]
