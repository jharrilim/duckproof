# A call through `self` is reported although the line runs without making the call.
import sys

flag = len(sys.argv) > 5


class Loader:
    def read(self, source):
        return source.name

    def load(self):
        return flag and self.read(None)                 # pycheck: error[type::duck-constraint] `None` cannot be passed as `source`.  Python: False, no raise

    def load2(self):
        return self.read(None) if flag else "skipped"   # pycheck: error[type::duck-constraint].  Python: "skipped"


print(Loader().load(), Loader().load2())



class Loader2:
    def read(self, source):
        return source.name

    def pending(self):
        jobs = (self.read(1, 2) for _ in (1,))          # pycheck: error[type::arity] `read` takes 1 positional argument(s) but 2 were given.  Python: nothing consumes the generator, no raise
        return 1


print(Loader2().pending())
