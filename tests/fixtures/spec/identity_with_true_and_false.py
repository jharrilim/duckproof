# Identity comparisons (6.10.3): `True` and `False` are the only objects of `bool` (3.2, "Booleans"),
# so a `bool` that is not one of them is the other, and one that is neither is not a `bool`.
import sys

flag = len(sys.argv) > 5
yes = bool(len(sys.argv))
no = not yes
text_or_flag = "a" if not flag else yes

if yes is True:
    reveal_type(yes)  # expect: Literal[True]

if no is True:
    pass
else:
    reveal_type(no)  # expect: Literal[False]

if yes is not False:
    reveal_type(yes)  # expect: Literal[True]

if text_or_flag is True:
    pass
elif text_or_flag is False:
    pass
else:
    reveal_type(text_or_flag)  # expect: Literal["a"]
