class Motor:
    def listen(self, port):
        return port


def install():
    from engine.main import put

    put(Motor())
