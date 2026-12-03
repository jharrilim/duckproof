# A name nothing binds is reported even where `exec` or `eval` runs code. Given a namespace of
# their own, they bind names there, not in the module; on a path only Python 2 takes, they do
# not run on Python 3. Either made every such name go unreported in the module: found in bottle,
# whose template engine runs `eval(code, env)`.
import sys

PY3 = sys.version_info[0] == 3

if PY3:
    def reraise(error):
        raise error
else:
    eval(compile("def reraise(error): raise error", "<py2>", "exec"))


def render(code, env):
    eval(code, env)
    exec(code, {"x": 1})
    return escape(code)  # error: `escape` is not defined


def fail(error):
    return reraise(error)
