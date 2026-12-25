# 5.3.1: `import` gives what `sys.modules` holds under the name, which a module may have put there in
# place of itself as it ran.
from engine import motor

reveal_type(motor.listen(1))  # expect: Literal[1]


def later():
    from engine import motor

    return motor.listen(2)


reveal_type(later())  # expect: Literal[2]
