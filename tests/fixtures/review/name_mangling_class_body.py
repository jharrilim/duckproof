# Class-private names (`__name`) written in a class body are stored mangled by Python
# (`_Registry__items`), and reads through `self.__x` / `cls.__x` in the class's methods are
# mangled the same way. duckproof mangles the reads (hir/src/lower.rs `mangle`) but stores the
# class body's own bindings (`def __helper`, `__items = []`) under the unmangled name, so every
# use of a private method or private class attribute is a missing attribute.
#
# was: error[type::failing-call] at lines 31, 32, 33 ("`Registry` has no attribute
#          `_Registry__helper`" etc.), error[type::missing-attribute] at line 34; reveals `Error`.
# Python:  every line runs; prints 1, 'none', 3, 'none'.


class Registry:
    __items = []
    __default = "none"

    @classmethod
    def add(cls, item):
        cls.__items.append(item)
        return len(cls.__items)

    def default(self):
        return self.__default

    def __helper(self):
        return 3

    def use(self):
        return self.__helper()


reveal_type(Registry.add("a"))           # error: failing-call (Python: 1)
reveal_type(Registry().default())        # error: failing-call (Python: 'none')
reveal_type(Registry().use())            # error: failing-call (Python: 3)
reveal_type(Registry._Registry__default) # error: missing-attribute (Python: 'none')
