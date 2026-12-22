# Methods a class of the project inherits from a class of the standard library that its class
# statement lists, and module functions a stub binds to a method of an object the module keeps.
import ast
import logging
import multiprocessing
import random
import threading


# `random.shuffle = _inst.shuffle`: the method of the module's own `Random`, bound to it.
reveal_type(random.shuffle)
reveal_type(random.randint(1, 3))
reveal_type(multiprocessing.cpu_count())
random.shuffle([1, 2], zz_bad=1)


# A name no class of the project defines is looked for in the library classes listed (3.3.3.4).
class Worker(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.result = None

    def run(self):
        self.result = "done"


class Handler(logging.StreamHandler):
    pass


class Names(ast.NodeVisitor):
    def __init__(self):
        self.names = []

    def visit_Name(self, node):
        self.names.append(node.id)


def use(worker: Worker, handler: Handler) -> None:
    worker.start(zz_bad=1)
    handler.setFormatter(None, zz_bad=1)


worker = Worker()
reveal_type(worker.start)
worker.start(1)
# The library's code is not followed: `start` runs `run`, `visit` each `visit_...`, and what
# they set is not known after.
worker.start()
reveal_type(worker.result)
names = Names()
names.visit(ast.parse("x"))
reveal_type(names.names)


# A class of the project that defines the name answers for it, wherever it is in the order.
class Quiet(threading.Thread):
    def start(self, now):
        return now


Quiet().start(now=True)
