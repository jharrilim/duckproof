from .buffer import Buffer
from .keys import Keys


class App:
    def __init__(self):
        self.buffer = Buffer(self)
        self.keys = Keys()

    def run(self, times):
        return times


def get_app():
    return App()
