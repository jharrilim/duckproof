# A generator's body runs when it is gone through, not when the generator function is
# called (nor where a generator expression is written). duckproof works out what a generator
# yields at the call, from the state at that moment (infer/call.rs `generator_elements`, run at the
# call; infer/flow.rs `infer_comprehension` for a generator expression), and the
# `Iterable[T]` it gives keeps that `T` however the state changes before the loop runs.
#
# was: error[type::missing-attribute] "`None` has no attribute `upper`" at lines 24 and 30;
#          reveal_type at 45, 52, 60 shows the yielded type as it was at the call.
# Python:  prints DONE twice; reveals 'changed', [3], [1, 2, 'three'].


class Job:
    def __init__(self):
        self.result = None

    def results(self):
        yield self.result


job = Job()
pending = job.results()      # nothing has run yet
job.result = "done"
for r in pending:
    print(r.upper())         # error: `None` has no attribute `upper` (Python: DONE)

job2 = Job()
later = (job2.result for _ in range(1))   # a generator expression: also runs when gone through
job2.result = "done"
for r in later:
    print(r.upper())         # error: `None` has no attribute `upper` (Python: DONE)


class Counter:
    def __init__(self):
        self.n = 0

    def values(self):
        yield self.n


c = Counter()
it = c.values()
c.n = "changed"
for v in it:
    reveal_type(v)           # Literal[0] (Python: 'changed')

config = {"mode": "dev"}
def modes():
    yield config["mode"]
g = modes()
config["mode"] = 3
reveal_type(list(g))         # list[Literal["dev"]] (Python: [3])

def each(items):
    for item in items:
        yield item
data = [1, 2]
lazy = each(data)
data.append("three")
reveal_type(list(lazy))      # list[int] (Python: [1, 2, 'three'])
