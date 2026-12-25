# 5.4.2: loading a submodule binds it in its package, and `from .Span import Span` there then binds the
# name to the class. A method that reads it from the package runs once that is done.
import kit

reveal_type(kit.Span().ends(kit.Epoch()))  # expect: Literal[True]
reveal_type(kit.Epoch().spans(1))  # expect: Literal[False]
reveal_type(kit.Span().held())  # expect: Literal["plain"]
