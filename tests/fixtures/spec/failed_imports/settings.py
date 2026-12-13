from registry import registry

if not registry.ready:
    raise LookupError("not configured")
name = "settings"
