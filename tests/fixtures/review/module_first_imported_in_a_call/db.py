class Session:
    def commit(self):
        return "committed"


current = None


def connect():
    global current
    current = Session()
