_configured = False
_values = {}


def configure(**options):
    global _configured
    _values.update(options)
    _configured = True


def __getattr__(name):
    if not _configured:
        raise AttributeError("settings are not configured yet: " + name)
    return _values[name]
