# An iterator gives each item once (data model, "Iterator Types"): gone through to the end, it gives
# nothing more. A function that goes through a parameter more than once, given an iterator, gets
# nothing the second time; so does a variable holding one, gone through again.
from typing import Iterable, Sequence


def total_and_rows(rows):
    total = sum(rows)
    for row in rows:
        print(row, total)


def either(rows, flag):
    if flag:
        return list(rows)
    for row in rows:
        print(row)


def header_then_rest(lines):
    for line in lines:
        if line.startswith("#"):
            break
    for line in lines:
        print(line)


def declared(chunks: Iterable[bytes]) -> bytes:
    size = sum(len(c) for c in chunks)
    return b"".join(chunks)


def declared_sequence(items: Sequence[str]) -> list:
    return sorted(items) + list(items)


def hands_on(rows):
    total_and_rows(rows)


def per_outer(keys, rows):
    for key in keys:
        for row in rows:
            print(key, row)


def main(data):
    total_and_rows(x * 2 for x in [1, 2, 3])
    total_and_rows([1, 2, 3])
    total_and_rows(map(int, ["1"]))
    either(iter([1]), True)
    header_then_rest(iter(["#", "a"]))
    hands_on(x for x in [1])
    per_outer([1, 2], (r for r in [3]))
    rows = (r for r in [1])
    total_and_rows(rows)



def gen():
    yield 1


def local_twice(data):
    rows = (r * 2 for r in data)
    total = sum(rows)
    for row in rows:
        print(row, total)


def local_list(data):
    rows = [r * 2 for r in data]
    total = sum(rows)
    for row in rows:
        print(row, total)


def branches(data, flag):
    rows = map(str, data)
    if flag:
        return list(rows)
    return ", ".join(rows)


def header(path):
    lines = iter(open(path))
    for line in lines:
        if line == "\n":
            break
    body = list(lines)
    return body


def rebound(data):
    rows = gen()
    first = list(rows)
    rows = gen()
    return first + list(rows)


def in_loop(keys):
    rows = gen()
    for key in keys:
        for row in rows:
            print(key, row)


# Quiet: an inner loop that takes items up to a marker, inside a loop over the same iterator; and
# a pass that ends in `break`, which does not go round again.
def tokens_idiom(tokens):
    out = []
    for tag, key in tokens:
        if tag == "section":
            inner = []
            for token in tokens:
                if token == ("end", key):
                    break
                inner.append(token)
            out.append(inner)
    return out


def build(args):
    values = {}
    arg_iter = enumerate(args)
    while True:
        try:
            i, a = next(arg_iter)
        except StopIteration:
            break
        if i > 2:
            values["rest"] = [a] + [a for _, a in arg_iter]
            break
    return values


def main():
    tokens_idiom(iter([("section", "a"), ("end", "a")]))


def in_loop_break(args):
    it = iter(args)
    while True:
        rest = [a for a in it]
        break
    return rest
