# When the right operand is an instance of a SUBCLASS of the left operand's class and overrides
# the reflected method, Python tries the right operand's method first. The checker uses the left's.
import sys


class Money:
    def __eq__(self, other):
        return False

    def __add__(self, other):
        return None


class Euro(Money):
    def __eq__(self, other):
        return True

    def __radd__(self, other):
        return sys


reveal_type(Money() == Euro())                # pycheck: `Literal[False]`.  Python: True
total = Money() + Euro()
reveal_type(total)                            # pycheck: `None`.  Python: module
total.argv                                    # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine

if Money() == Euro():
    ok = sys
else:
    ok = None
ok.argv                                       # pycheck: error[type::missing-attribute].  Python: fine
