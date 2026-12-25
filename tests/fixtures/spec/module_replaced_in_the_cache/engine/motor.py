import sys

del sys.modules["engine.motor"]
from engine import default

default.install()
