# Registers itself as it is imported, in whichever program imports it first.
from registry import catalog, registry

registry.names.append("plugin")
