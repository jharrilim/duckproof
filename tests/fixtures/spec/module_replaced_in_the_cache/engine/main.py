import sys


def put(motor):
    import engine

    engine.motor = motor
    sys.modules["engine.motor"] = motor
