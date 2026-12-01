# `self.method(...)` is checked against the class's own method and its overrides in subclasses,
# but a subclass can put ANOTHER class's method first in the MRO (a mixin), and a subclass can be
# made without a `class` statement.
class Base:
    def render(self, text):
        return text

    def show(self):
        return self.render("a", "b")  # pycheck: error[type::arity] `render` takes 1 positional argument(s) but 2 were given.  Python: fine


class WideMixin:
    def render(self, text, suffix):
        return text + suffix


class Page(WideMixin, Base):          # Page.render is WideMixin.render: Page does not define it itself
    pass


print(Page().show())


class Base2:
    def render(self, text):
        return text

    def show(self):
        return self.render("a", "b")  # pycheck: error[type::arity].  Python: fine


def wide(self, text, suffix):
    return text + suffix


Page2 = type("Page2", (Base2,), {"render": wide})     # a subclass made by calling `type`
print(Page2().show())


class Meta(type):
    def __new__(mcs, name, bases, namespace):
        namespace["render"] = wide                    # the metaclass replaces the method
        return super().__new__(mcs, name, bases, namespace)


class Base3(metaclass=Meta):
    def render(self, text):
        return text

    def show(self):
        return self.render("a", "b")  # pycheck: error[type::arity].  Python: fine


print(Base3().show())


class Base4:
    def render(self, text):
        return text

    def show(self):
        return self.render("a", "b")  # pycheck: error[type::arity].  Python: fine, `self` is a Duck


class Duck:
    def render(self, text, suffix):
        return text + suffix


print(Base4.show(Duck()))             # a plain function called with another object as `self`
