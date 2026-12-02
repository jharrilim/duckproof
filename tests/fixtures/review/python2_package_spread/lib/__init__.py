import sys
if sys.version_info[0] == 2:
    from lib._reraise_py2 import reraise
else:
    def reraise(tp, value, tb=None):
        raise value.with_traceback(tb)
