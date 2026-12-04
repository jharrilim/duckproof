# `app/handlers/` has no `__init__.py`: a namespace package, which Python 3 imports as
# `app.handlers` all the same. duckproof names this file `email` (the module name starts at the
# nearest directory without `__init__.py`), which also hides the standard library's `email`.
def send(message):
    return "sent " + message
