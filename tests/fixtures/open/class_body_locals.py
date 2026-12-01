# Names given to a class through `locals()` / `vars()` in its body are not seen: the class is
# still taken to have exactly what the body assigns by name.
class Colours:
    for _name in ("red", "green"):
        locals()[_name] = _name.upper()


print(Colours().red)                          # pycheck: error[type::missing-attribute] `Colours` has no attribute `red`.  Python: prints RED


class Shape:
    def area(self, scale):
        return scale

    def describe(self):
        return self.area(2, 3)                # pycheck: error[type::arity] `area` takes 1 positional argument(s) but 2 were given.  Python: fine


class Square(Shape):
    vars()["area"] = lambda self, scale, unit: scale * unit


print(Square().describe())                    # pycheck: error[type::failing-call] this call fails.  Python: prints 6
