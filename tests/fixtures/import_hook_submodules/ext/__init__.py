# Installs an import hook, which may make up any submodule of any package: Flask's `flask.ext`
# finds `flask.ext.foo` as `flask_foo`.
import sys


class Redirect(object):
    def find_module(self, fullname, path=None):
        return None


sys.meta_path.append(Redirect())
