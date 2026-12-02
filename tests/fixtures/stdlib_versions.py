# Importing a module of the standard library that the version of Python the code is to run
# on does not have. A warning: it rests on typeshed's list of versions, and a package
# installed beside the code may provide the module. The version is the newest typeshed
# knows of, unless one is given.
import json
import sys


def legacy():
    # Not called: on a new enough Python each of these imports raises.
    import cgi                        # warning: removed in 3.13
    import imp                        # warning: removed in 3.12
    from asyncore import dispatcher   # warning, once, at the module
    from tkinter import tix           # warning: a submodule removed in 3.13
    import tomllib                    # added in 3.11: a warning only for an older version
    return cgi, imp, dispatcher, tix, tomllib


# A failed import is caught.
try:
    import telnetlib
except ImportError:
    telnetlib = None

# The version is asked first.
if sys.version_info >= (3, 12):
    from types import ModuleType as new_module
else:
    from imp import new_module

PY311 = sys.version_info >= (3, 11)
if not PY311:
    import xdrlib


# `distutils` is provided by setuptools once the standard library no longer has it.
def package():
    from distutils.core import setup
    return setup


print(json.dumps([telnetlib is None, new_module.__name__]))
