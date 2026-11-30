"""Runs toolz's tests without pytest: every `test_*` function of every test module.
Prints `PASS` or `FAIL <first failure>`. Usage: runtests.py <dir containing the package>"""
import importlib, os, sys, signal, traceback, io, contextlib
root = sys.argv[1]
# A stand-in for the two things the tests use pytest for.
import types, warnings
_pytest = types.ModuleType("pytest")
@contextlib.contextmanager
def _warns(category):
    with warnings.catch_warnings(record=True):
        warnings.simplefilter("always")
        yield
_pytest.warns = _warns
class _Mark:
    def skipif(self, condition, reason=""):
        return (lambda test: (lambda: None)) if condition else (lambda test: test)
_pytest.mark = _Mark()
sys.modules["pytest"] = _pytest
sys.path.insert(0, root)
def out(signum, frame): raise TimeoutError()
signal.signal(signal.SIGALRM, out)
signal.alarm(60)
failures = []
skip = set(sys.argv[2:])
try:
    for sub in ("toolz/tests", "toolz/sandbox/tests"):
        directory = os.path.join(root, sub)
        if not os.path.isdir(directory): continue
        for name in sorted(os.listdir(directory)):
            if not (name.startswith("test_") and name.endswith(".py")): continue
            module_name = sub.replace("/", ".") + "." + name[:-3]
            try:
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    module = importlib.import_module(module_name)
            except ModuleNotFoundError as e:
                if e.name == "pytest": continue
                failures.append(f"{module_name}: import {type(e).__name__}"); continue
            except BaseException as e:
                failures.append(f"{module_name}: import {type(e).__name__}"); continue
            for attr in sorted(dir(module)):
                if not attr.startswith("test"): continue
                test = getattr(module, attr)
                if not callable(test): continue
                key = f"{module_name}.{attr}"
                if key in skip: continue
                try:
                    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                        test()
                except TimeoutError: raise
                except BaseException as e:
                    failures.append(f"{key}: {type(e).__name__}")
except TimeoutError:
    failures.append("TIMEOUT")
print("FAIL " + " | ".join(failures[:400]) if failures else "PASS")
