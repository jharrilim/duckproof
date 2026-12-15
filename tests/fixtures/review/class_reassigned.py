# Assigning `__class__` changes what an object is. The checker follows it for an object only
# the running code's variables refer to, between classes of the project laid out alike.
class Draft:
    def kind(self):
        return 1


class Final:
    extra = "e"

    def kind(self):
        return "final"

    def __getitem__(self, key):
        return key

    def __call__(self):
        return 1


def first(p):
    return p[0]


doc = Draft()
doc.__class__ = Final

reveal_type(isinstance(doc, Draft))   # duckproof: Literal[False]  python: False
r = 1
if isinstance(doc, Draft):
    r = "s"
reveal_type(r)                        # duckproof: Literal[1]      python: 1
reveal_type(doc.kind())               # duckproof: Literal["final"] python: 'final'
first(doc)                            # python: fine
reveal_type(doc.extra)                # duckproof: Literal["e"]    python: 'e'
doc()                                 # python: fine
for _ in doc:                         # (Final has __getitem__: iterable until IndexError)
    break
