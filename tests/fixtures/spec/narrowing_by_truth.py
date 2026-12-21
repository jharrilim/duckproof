# Truth value testing (Library Reference, "Truth Value Testing"): `None`, `False`, zeros and empty
# strings and tuples are false, so a value found true is none of those.
import sys

flag = len(sys.argv) > 5


class Holder:
    def __init__(self, held):
        self.held = held


text = "" if flag else "a"
if text:
    reveal_type(text)  # expect: Literal["a"]

number = 0 if flag else 3
if number:
    reveal_type(number)  # expect: Literal[3]

answer = False if flag else "yes"
if answer:
    reveal_type(answer)  # expect: Literal["yes"]

pair = () if flag else (1, 2)
if pair:
    reveal_type(pair)  # expect: tuple[Literal[1], Literal[2]]

holder = Holder("" if flag else 1)
if holder.held:
    reveal_type(holder.held)  # expect: Literal[1]

if not text:
    pass
else:
    reveal_type(text)  # expect: Literal["a"]

