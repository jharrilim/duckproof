# Registers itself as it is imported, in whichever program imports it first.
from registry import catalog

catalog.names.append("loader")
catalog.ready = True
