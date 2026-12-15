# Settings, as Django's are: read from a module named in the environment, made when first read,
# unless the program configures them itself first.
import os
from importlib import import_module


class Holder(object):
    def __init__(self, **options):
        for name, value in options.items():
            setattr(self, name, value)


class LazySettings(object):
    _wrapped = None

    def __getattr__(self, name):
        if self._wrapped is None:
            module = import_module(os.environ.get("SETTINGS_MODULE", "cookie_settings"))
            self._wrapped = Holder(storage=getattr(module, "STORAGE"))
        return getattr(self._wrapped, name)

    def configure(self, **options):
        self._wrapped = Holder(**options)


settings = LazySettings()
