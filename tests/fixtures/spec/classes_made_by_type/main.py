# Classes made by `type(name, bases, namespace)`, as the builtin `type` and the reference's
# class creation (3.3.3.3-3.3.3.6) define it: the class is made as a class statement makes
# one, by the most derived metaclass of its bases, whose `__new__` runs with the namespace;
# the namespace's keys become the class's attributes. The bases are not changed by it: only
# code that runs (the metaclass, `__init_subclass__`, `__set_name__`) could change them. A key
# whose value is not known gives the class an attribute under a name not known.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os

import models
from models import Base, Plain

key = "field_" + str(os.environ.get("CLASS_KEY", "x"))

# --- A key not known: the class has a name not known; its bases are as they were.
Sub = type("Sub", (Base,), {key: 1, "__module__": __name__})
reveal_type(Base.kind)  # expect: Literal["base"]
reveal_type(Base.helper())  # expect: Literal[1]
reveal_type(Sub.made_by)  # expect: Literal["Meta"]
reveal_type(Sub.kind)  # expect: Literal["base"]
reveal_type(getattr(Sub, key))  # expect: Literal[1]

Loose = type("Loose", (Plain,), {key: 2})
reveal_type(Plain.kind)  # expect: Literal["plain"]
reveal_type(Loose.kind)  # expect: Literal["plain"]

# --- Every key known: the class has what the namespace holds, made by the metaclass.
Known = type("Known", (Base,), {"other": 2})
reveal_type(Known.made_by)  # expect: Literal["Meta"]
reveal_type(Known.other)  # expect: Literal[2]
reveal_type(Known.kind)  # expect: Literal["base"]
reveal_type(type(Known) is models.Meta)  # expect: Literal[True]

# --- The base read from a module, as `models.Model` is.
Through = type("Through", (models.Base,), {key: 3, "__module__": __name__})
reveal_type(models.Base.kind)  # expect: Literal["base"]
reveal_type(Through.made_by)  # expect: Literal["Meta"]
reveal_type(issubclass(Through, Base))  # expect: Literal[True]
