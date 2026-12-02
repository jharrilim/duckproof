# What a format spec in an f-string calls runs.
class Cfg:
    def __init__(self):
        self.used = None

    def width(self):
        self.used = "yes"
        return 4


c = Cfg()
print(f"{'a':>{c.width()}}")
reveal_type(c.used.upper())
