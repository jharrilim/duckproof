# A call cut short is given its function's summary, and an application is kept for the next
# call made with the same arguments in the same state. One that reaches a function defined in
# another (peewee's `sort_models` and its `dfs`) is kept too: what the closure's variables hold,
# as the call sees them, is part of what is compared. Each call of `mark` below closes over an
# object and a value of its own, so the second does not reuse what the first did. (The summary
# gives up on what `mark` holds either way; what this guards is that the second call is not
# given the first's value, which Python's run of it would show to be wrong.)
import os


class Holder(object):
    def __init__(self):
        self.mark = None


def mark(holder, value):
    def visit(depth):
        holder.mark = value
        if os.environ.get("DEEPER"):
            # The same argument again: cut short, and given the summary.
            visit(depth)

    visit(0)
    visit(0)
    return holder


first = mark(Holder(), "a")
second = mark(Holder(), 1)
reveal_type(first.mark)
reveal_type(second.mark)
