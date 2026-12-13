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
import loaders  # noqa: E402

reveal_type(len(catalog.names))  # expect: Literal[1]
