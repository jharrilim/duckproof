class Config:
    debug = False

    def __init__(self, name):
        self.name = name


config = Config("prod")
reveal_type(config.name)
reveal_type(config.debug)
config.missing

# Every object has `__dict__`, `__class__` and the like without its class defining them.
reveal_type(config.__dict__)
