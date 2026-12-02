# Attributes read from a module that is still running. Imported first, `registry` runs
# `handlers`, which reads `registry.DEFAULT` before `registry` binds it; `handlers` imported
# first runs `registry`, which reads `handlers.handle` before `handlers` binds it.
import regs.handlers as handlers

DEFAULT = "plain"
HANDLERS = [handlers.handle]
