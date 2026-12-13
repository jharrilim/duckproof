# A script of its own. Imported, its top level runs; run, its `__main__` block runs too.
import registry
from registry import counter, settings_box

counter.value = 1
registry.mode = "tool"

if __name__ == "__main__":
    settings_box.ready = True
