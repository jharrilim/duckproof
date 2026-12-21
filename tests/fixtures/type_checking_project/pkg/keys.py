import typing

if typing.TYPE_CHECKING:
    from .app import App


class Keys:
    def press(self):
        return None


# Never bound: this raises `NameError`, which is not said.
def reads(app):
    return isinstance(app, App)
