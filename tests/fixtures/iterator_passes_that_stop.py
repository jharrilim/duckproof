# `in`, `any` and `all` go through an iterator until an item decides them, and to the end where
# none does: there, what goes through it next gets nothing.


def accepts(header):
    types = (part.strip() for part in header.split(","))
    has_json = any(kind == "json" for kind in types)
    has_sse = any(kind == "sse" for kind in types)  # warning: nothing left where no json
    return has_json, has_sse


def looked_for(headers):
    keys = (pair[0] for pair in headers)
    has_length = b"content-length" not in keys
    has_type = b"content-type" not in keys  # warning
    return has_length, has_type


def rest_after_start(lines):
    it = iter(lines)
    if "start" in it:
        return list(it)  # fine: the items after "start"
    return []


def rest_after_true(values):
    it = iter(values)
    if any(it):
        return list(it)  # fine
    return list(it)  # warning: `any` found nothing, and went to the end


def rest_after_break(lines):
    it = iter(lines)
    for line in it:
        if not line:
            break
    return list(it)  # fine: a loop that may stop early


def from_a_list(header):
    types = [part.strip() for part in header.split(",")]
    return any(t == "json" for t in types), any(t == "sse" for t in types)  # fine
