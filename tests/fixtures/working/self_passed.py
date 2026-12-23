import argparse
class R:
    def __init__(self): argparse.ArgumentParser().parse_args(["--titel","1"][:0], namespace=self); 
    def go(self): return self.titel
p = argparse.ArgumentParser(); p.add_argument("--titel")
print(p.parse_args(["--titel","1"], namespace=R()).go())
