# Assignment to an attribute reference (7.2): `item.name = value` sets the name on the object
# `item` refers to (3.3.2), and on no other object of another class with the same attribute.


class Request:
    def finish(self):
        return "finished"


class Item:
    pass


class Recorder:
    def __init__(self, request):
        self._request = request

    def record(self):
        return self._request.finish()


def teardown(item):
    item._request = False


recorder = Recorder(Request())
item = Item()
teardown(item)
reveal_type(item._request)  # expect: Literal[False]
reveal_type(recorder._request)  # expect: Request
reveal_type(recorder.record())  # expect: Literal["finished"]

other = Recorder(Request())
teardown(other)
reveal_type(other._request)  # expect: Literal[False]
