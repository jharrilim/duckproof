# Names added to the builtins by a call rather than `builtins.name = ...`: `setattr` on the
# builtins module, an item of `builtins.__dict__`, and `gettext.install(..., names=[...])`,
# which installs `ngettext` (and `_`, which duckproof already allows). hir/src/names.rs records only `builtins.x = ...` /
# `__builtin__.x = ...` assignments in `builtins_added`.
#
# was: error[name::undefined] at line 11 (`SETTINGS_LOADED`), line 12 (`ngettext`) and
#          line 13 (`PROJECT_ROOT`).
# Python:  prints "True", "2 files", "/srv/app".
import boot

print(SETTINGS_LOADED)
print(ngettext("%d file", "%d files", 2) % 2)
print(PROJECT_ROOT)
