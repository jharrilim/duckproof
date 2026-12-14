from registry import Registering


class Article(metaclass=Registering):
    pass


class Plain:
    pass


Made = type("Made", (), {})
