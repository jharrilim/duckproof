# A method that loops over a collection its object holds and changes it through the same
# attribute: `self.items.remove(x)` changes the list the attribute holds, which the loop is going
# through (Library Reference, "Mutable Sequence Types", "Mapping Types").


class Pool:
    def __init__(self):
        self._connections = []
        self._waiting = {}

    def clean(self):
        for connection in self._connections:
            if connection.is_closed():
                self._connections.remove(connection)  # warning: skips the item after it

    def expire(self, now):
        for key, deadline in self._waiting.items():
            if deadline < now:
                del self._waiting[key]  # warning: may change the size

    def clean_copy(self):
        for connection in list(self._connections):
            if connection.is_closed():
                self._connections.remove(connection)  # fine: a copy

    def rebuild(self):
        for connection in self._connections:
            self._connections = []  # fine: rebinds the attribute; the loop keeps the old list
            self._connections.append(connection)
