# Registers itself as it is imported. Only `late.py` imports it by name.
from registry import catalog

catalog.names.append("plugin")
