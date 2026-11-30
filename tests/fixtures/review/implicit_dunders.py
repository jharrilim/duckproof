class Lazy:
    def __init__(self):
        self.data = None

    def __len__(self):
        self.data = [1]
        return 1

    def __bool__(self):
        self.data = "bool"
        return True

    def __eq__(self, other):
        self.data = "eq"
        return True

    def __str__(self):
        self.data = "str"
        return ""

    def __iter__(self):
        self.data = "iter"
        return iter(())

    def __getitem__(self, i):
        self.data = "getitem"
        return 1

    def __add__(self, other):
        self.data = "add"
        return 1


z = Lazy()
len(z)
reveal_type(z.data)
if z.data is None:
    reveal_type("wrong branch")

z = Lazy()
if z:
    pass
reveal_type(z.data)

z = Lazy()
z == 1
reveal_type(z.data)

z = Lazy()
print(z)
reveal_type(z.data)

z = Lazy()
for _ in z:
    pass
reveal_type(z.data)

z = Lazy()
z[0]
reveal_type(z.data)

z = Lazy()
z + 1
reveal_type(z.data)
