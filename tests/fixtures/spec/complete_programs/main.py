# Complete programs, as the language reference defines them (9.1): each starts in a fresh
# environment, where only the modules it imports run, each once (5.3). Another script beside it
# that changes what a module made, at its top level or in its `__main__` block, or imports a
# module by a name not known, does so in its own program: here, none of that happened.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from registry import catalog, registry

reveal_type(registry.ready)  # expect: Literal[False]
reveal_type(registry.settings)  # expect: None
reveal_type(len(registry.names))  # expect: Literal[0]

# This program's own changes are its own.
registry.settings = "main"
reveal_type(registry.settings)  # expect: Literal["main"]

# A module that registers itself as it is imported does so here, where it is first imported.
import plugins  # noqa: E402

reveal_type(registry.names)  # expect: list[str]
reveal_type(len(registry.names))  # expect: Literal[1]

# One another program imported first: it registered itself there too. Here it has not run yet,
# and does so now.
reveal_type(len(catalog.names))  # expect: Literal[0]
reveal_type(catalog.ready)  # expect: Literal[False]
import loaders  # noqa: E402

reveal_type(len(catalog.names))  # expect: Literal[1]
reveal_type(catalog.ready)  # expect: Literal[True]

# A receiver another program connected as it imported its module: here, once this program
# imports it.
from registry import box, changed, extras, queue, saved  # noqa: E402

reveal_type(saved.connected)  # expect: Literal[False]
reveal_type(len(saved.receivers))  # expect: Literal[0]
import receivers  # noqa: E402

reveal_type(saved.connected)  # expect: Literal[True]
reveal_type(len(saved.receivers))  # expect: Literal[1]

# One connected by a module this program never imports: not here.
reveal_type(changed.connected)  # expect: Literal[False]
reveal_type(len(changed.receivers))  # expect: Literal[0]

# What this program changed before importing a module, and what the module changes then.
queue.names.append("main")
import tasks  # noqa: E402

reveal_type(len(queue.names))  # expect: Literal[2]

# Handed to code the checker does not follow by a module, when another program imported it:
# here, only once this program imports it.
reveal_type(box.settings)  # expect: None
import archive  # noqa: E402

reveal_type(box.settings)  # expect: Literal["archived"]

# A module that another module imports runs where that one is first imported here.
reveal_type(len(extras.names))  # expect: Literal[0]
import bundle  # noqa: E402

reveal_type(len(extras.names))  # expect: Literal[1]

# A class another program wrote, by its own code and by a module it imported first: here, as
# its body made it, until this program imports that module.
from registry import Defaults  # noqa: E402

reveal_type(Defaults.mode)  # expect: Literal["plain"]
reveal_type(hasattr(Defaults, "theme"))  # expect: Literal[False]
import themes  # noqa: E402

reveal_type(Defaults.theme)  # expect: Literal["dark"]

# A function another program handed to code not followed has not been here: nothing has set an
# attribute on it, nor run it to set one on a class.
from registry import Plain, describe  # noqa: E402

reveal_type(hasattr(describe, "cached"))  # expect: Literal[False]
reveal_type(hasattr(Plain, "stamped"))  # expect: Literal[False]

# Imported here, the module that hands `stamp` on does so here too: `stamp` may run, and set
# `stamped` on any object, a class included.
import handoff  # noqa: E402, F401

reveal_type(hasattr(Plain, "stamped"))  # expect: Literal[False]

# What another program's own code did to what a module made, in ways the checker does not
# follow: here, none of it happened.
import registry as registry_module  # noqa: E402
from registry import Named, Pickled, Sized, add, add_more, bump, greet, welcome  # noqa: E402

reveal_type(greet.__name__)  # expect: Literal["greet"]
reveal_type(Sized.size)  # expect: Literal[1]
reveal_type(Named.size)  # expect: Literal[1]
reveal_type(Pickled.size)  # expect: Literal[1]
reveal_type(bump())  # expect: Literal[1]
reveal_type(add())  # expect: Literal[1]

# What a module another program imported first did as it ran: here, once this program imports
# it.
reveal_type(welcome.__name__)  # expect: Literal["welcome"]
reveal_type(registry_module.Tagged.kind)  # expect: Literal["plain"]
import wrapper  # noqa: E402, F401

reveal_type(welcome.__name__)  # expect: Literal["len"]
reveal_type(add_more())  # expect: Literal[2]
reveal_type(registry_module.Tagged.kind)  # expect: Literal["tagged"]
