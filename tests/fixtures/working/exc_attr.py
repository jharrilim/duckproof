class E(Exception):
    def go(self): return self.args, self.__traceback__, self.with_traceback, self.__cause__
class F(OSError):
    def go(self): return self.errno, self.strerror, self.filename
E().go(); F().go()
