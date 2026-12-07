# `__all__` written out is what `from pkg import *` binds: the names it lists, one beginning
# with `_` among them, and a submodule it lists, which the import loads. A name the module has
# but does not list is not bound. Before, every name not beginning with `_` was.
__all__ = ["shown", "_listed", "sub"]

shown = 1
_listed = "x"
hidden = 2.0
