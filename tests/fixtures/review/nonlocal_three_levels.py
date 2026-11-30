def level1():
    a = 1

    def level2():
        def level3():
            nonlocal a
            a = "three"

        return level3

    def get():
        return a

    return level2, get


level2, get = level1()
level3 = level2()
level3()
reveal_type(get())
