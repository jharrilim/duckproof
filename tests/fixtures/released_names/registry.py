# What `toggle` reads by name is this module's `settings`, wherever `toggle` is released.
settings = {"debug": False}


def toggle():
    settings["debug"] = True
