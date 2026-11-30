class Config:
    debug = False

    def __init__(self, name):
        self.name = name


config = Config("prod")
reveal_type(config.name)
reveal_type(config.debug)
config.missing
