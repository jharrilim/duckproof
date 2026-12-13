class Apps:
    ready = False

    def populate(self):
        self.ready = True

    def check(self):
        if not self.ready:
            raise RuntimeError("apps aren't loaded yet")


apps = Apps()


class Base(type):
    def __new__(cls, name, bases, attrs):
        if not any(isinstance(base, Base) for base in bases):
            return super().__new__(cls, name, bases, attrs)
        apps.check()
        return super().__new__(cls, name, bases, attrs)


class Model(metaclass=Base):
    pass
