# Assigning `__class__` changes what an object is; the checker goes on using the class it
# was created with.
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

reveal_type(isinstance(doc, Draft))   # pycheck: Literal[True]   python: False
r = 1
if isinstance(doc, Draft):
    r = "s"
reveal_type(r)                        # pycheck: Literal["s"]    python: 1
reveal_type(doc.kind())               # pycheck: Unknown         python: 'final'
first(doc)                            # pycheck: error duck-constraint (`Unknown` ... does not define __getitem__)   python: fine
reveal_type(doc.extra)                # pycheck: Unknown         python: 'e'
doc()                                 # python: fine
for _ in doc:                         # (Final has __getitem__: iterable until IndexError)
    break
