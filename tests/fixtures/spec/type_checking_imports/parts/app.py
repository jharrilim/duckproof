from .buffer import Buffer
from .buffer import seen as before

seen = before + " app"


class App:
    kind = "app"

    def __init__(self):
        self.buffer = Buffer(self)

    def run(self, times):
        return times


def get_app():
    return App()
