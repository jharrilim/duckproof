# Calling a generator function or a coroutine function, or building a generator expression,
# runs none of the body. What the body would require of the argument is reported at the call.
# (Strictly a false error: the line runs fine. It would fail later only if the generator is
# ever advanced.)
class Plain:
    pass


def gen(p):
    yield p[0]


async def co(p):
    return p.name


def lazy(p):
    return (x.name for x in p)


gen(Plain())            # pycheck: error duck-constraint (__getitem__)   python: fine
c = co(Plain())         # pycheck: error duck-constraint (name)          python: fine
c.close()
lazy([Plain()])         # pycheck: error duck-constraint (elements: name) python: fine
