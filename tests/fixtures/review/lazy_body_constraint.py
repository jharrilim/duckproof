# Calling a generator function or a coroutine function, or building a generator expression,
# runs none of the body. What the body would require of the argument was reported at the call
# as an error, which was false: the line runs fine. For a generator function it is now a
# warning, which says it fails when the generator is gone through.
class Plain:
    pass


def gen(p):
    yield p[0]


async def co(p):
    return p.name


def lazy(p):
    return (x.name for x in p)


gen(Plain())            # was: error duck-constraint (__getitem__)   python: fine
c = co(Plain())         # was: error duck-constraint (name)          python: fine
c.close()
lazy([Plain()])         # was: error duck-constraint (elements: name) python: fine
