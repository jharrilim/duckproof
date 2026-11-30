class Box:
    pass


def make():
    mode = "off"

    def turn_on():
        nonlocal mode
        mode = "on"

    def is_on():
        return mode == "on"

    return turn_on, is_on


turn_on, is_on = make()
