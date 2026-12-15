# Imports the storage the settings name, as `django.contrib.messages.storage` does.
from importlib import import_module

from config import settings

storage = import_module(settings.storage)
