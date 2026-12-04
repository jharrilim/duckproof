# duckproof follows a module's `__getattr__` with the name being read, and caches whether it
# raises per (module, name) for the rest of the run (infer/names.rs `ask_module_getattr`,
# `getattr_raises`). The first read here happens before `configure`, when it does raise; the
# cached answer is then used for the read after `configure`, when it does not.
#
# was: error[type::missing-attribute] at line 16: "`module[conf]` has no attribute `DEBUG`".
# Python:  prints "debug is True".
import conf

try:
    early = conf.DEBUG           # raises AttributeError now: settings not configured yet
except AttributeError:
    early = None

conf.configure(DEBUG=True)
print("debug is", conf.DEBUG)    # error: missing-attribute (Python: True)
