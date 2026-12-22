# Annotated assignment statements (7.2.2): with no value, `self.x: T` evaluates `self` and stores
# nothing, so the attribute is what other assignments give it, or not set at all.
import sys


class Stream:
    def write(self, data):
        return len(data)


class Socket(Stream):
    def close(self):
        return "closed"


class Connection:
    def __init__(self, stream):
        self.stream = stream


class SocketConnection(Connection):
    def __init__(self, socket):
        self.stream: Socket
        super().__init__(socket)


class OnlyDeclares:
    def __init__(self):
        self.later: int

    def start(self):
        self.later = 1


plain = Connection(Stream())
reveal_type(plain.stream)  # expect: Stream
over_socket = SocketConnection(Socket())
reveal_type(over_socket.stream)  # expect: Socket
reveal_type(over_socket.stream.close())  # expect: Literal["closed"]

waiting = OnlyDeclares()
reveal_type(hasattr(waiting, "later"))  # expect: Literal[False]
if len(sys.argv) < 100:
    waiting.start()
reveal_type(waiting.later)  # expect: Literal[1]
