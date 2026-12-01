# Names a module gets by `setattr` with a name that is not written out, or through
# `sys.modules[__name__]`.
#
# 1. infer/names.rs `module_lacks` asks whether *the module itself* sets attributes by name
#    (`sets_module_attributes`), not whether any other file does: `plugins.py` fills in
#    `registry` with `setattr(registry, _name, ...)`.
# 2. infer/names.rs `provides` (used for `from m import name`) does not look at
#    `sets_module_attributes` at all, though `module_lacks` (used for `m.name`) does: so
#    `colors.GREEN` is fine but `from colors import RED` is an error.
# 3. hir/src/names.rs does not count `sys.modules[__name__]` / `setattr` on it as binding
#    module names (only `exec`, `eval`, `globals()` and module-level `locals()`/`vars()`
#    make the file `dynamic`), so `colors.py`'s own reads are `name::undefined`.
#
# was: error[type::missing-attribute] at line 22 (`module[registry]` has no attribute
#          `alpha`); error[import::missing-name] at line 19 (`colors` does not define `RED`);
#          error[name::undefined] at colors.py:9 for `RED`, `GREEN` and `VERSION`.
# Python:  prints "red green 1.0", "ALPHA", "red green".
import plugins
from colors import RED
import colors
import registry
print(registry.alpha())
print(RED, colors.GREEN)
