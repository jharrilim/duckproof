# A dict or set whose size changes while a loop goes through it makes the loop's next step raise
# `RuntimeError`; a list taken from while a loop goes through it skips items. Found by following
# what runs: through a function the loop calls, and quiet for a copy, a `break`, or a key the dict
# already holds.
def drop_private(settings):
    for key in settings:
        if key.startswith("_"):
            del settings[key]


def drop_copy(settings):
    for key in list(settings):
        if key.startswith("_"):
            del settings[key]


def drop_first(settings):
    for key in settings:
        del settings[key]
        break


def rescale(weights):
    for key, value in weights.items():
        weights[key] = value * 2


def add_while(seen):
    for item in seen:
        seen.add(item + 1)


def remove_list(items):
    for item in items:
        if item < 0:
            items.remove(item)


def through_helper(cache):
    for key in cache:
        forget(cache, key)


def forget(cache, key):
    cache.pop(key)


s = {"_a": 1, "b": 2}
drop_private(s)
drop_copy({"_a": 1})
drop_first({"a": 1})
rescale({"a": 1})
add_while({1})
remove_list([-1, -2, 3])
through_helper({"a": 1})
d = {"a": 1}
for k in d:
    d["b"] = 2


seen = {1}
for item in seen:
    seen.add(item + 1)

items = [-1, -2, 3]
for item in items:
    if item < 0:
        items.remove(item)

nums = [1, 2]
for n in nums:
    if n > 5:
        nums.append(n)


def guarded(d):
    try:
        for k in d:
            del d[k]
    except RuntimeError:
        pass


def plain(d):
    for k in d:
        del d[k]


def reinsert(d):
    for k in d:
        d[k + "x"] = d.pop(k)


guarded({"a": 1})
plain({"a": 1})
reinsert({"a": 1})
