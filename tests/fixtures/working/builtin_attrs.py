class R:
    def go(self): return self.__class__, self.__dict__, self.__module__, self.__doc__, self.__weakref__, self.__reduce_ex__, self.__dir__, self.__sizeof__, self.__hash__
R().go()
