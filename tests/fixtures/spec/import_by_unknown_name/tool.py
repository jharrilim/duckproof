# A script of its own. Imported, its top level runs, and its `else` block; run, its `__main__`
# block runs instead.
import registry
from registry import counter, flags, settings_box

counter.value = 1
registry.mode = "tool"

if __name__ == "__main__":
    settings_box.ready = True
else:
    flags.ready = True
