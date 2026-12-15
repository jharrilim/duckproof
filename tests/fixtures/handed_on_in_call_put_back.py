# A method is handed to code that is not followed, inside a call that takes too much work to
# follow. The call is put back as if it had not started, and then taken to do anything: the method
# has been handed on all the same, so what it changes is not known (it was taken to be unchanged).
import json


def step1(a, b, t):
    for _ in range(b):
        if a:
            t = step2(a, b, t)
        else:
            t = step2(b, a, t)
    return t


def step2(a, b, t):
    for _ in range(b):
        if a:
            t = step3(a, b, t)
        else:
            t = step3(b, a, t)
    return t


def step3(a, b, t):
    for _ in range(b):
        if a:
            t = step4(a, b, t)
        else:
            t = step4(b, a, t)
    return t


def step4(a, b, t):
    for _ in range(b):
        if a:
            t = step5(a, b, t)
        else:
            t = step5(b, a, t)
    return t


def step5(a, b, t):
    for _ in range(b):
        if a:
            t = step6(a, b, t)
        else:
            t = step6(b, a, t)
    return t


def step6(a, b, t):
    for _ in range(b):
        if a:
            t = step7(a, b, t)
        else:
            t = step7(b, a, t)
    return t


def step7(a, b, t):
    if a:
        t += 1
    if b:
        t += 2
    return t


def run_with(plugin, n):
    json.dumps(object(), default=plugin.note)
    return step1(n, n, 0)


def collected(n):
    seen = []

    class Plugin:
        def note(self, value):
            seen.append(value)

    run_with(Plugin(), n)
    reveal_type(seen)
    return len(seen)


collected(1)
