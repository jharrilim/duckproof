import argparse
class R:
    def go(self): return self.titel
p = argparse.ArgumentParser(); p.add_argument("--titel")
p.parse_args(["--titel","1"], namespace=R()).go()
