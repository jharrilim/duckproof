class I:
    pass


def needy(o):
    return o.y


i = I()
setattr(I, "y", 1)
needy(i)


class M:
    @classmethod
    def install(cls):
        cls.z = 1


M.install()
M().z
