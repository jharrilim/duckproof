# Imported by main.py after it has configured `settings`. Checked before main.py (files are
# taken in name order, or in the order given), it is treated as if it were run on its own.
import settings

print(settings.backend.argv)          # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python (main.py): fine


def describe():
    return settings.backend.argv


describe()                            # pycheck: error[type::failing-call] this call fails.  Python (main.py): fine
