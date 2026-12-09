# A package whose `__init__` defines a function that imports a subpackage, as django's
# `setup()` does with `from django.apps import apps`. The function is never called, so the
# subpackage first runs at the import below, as Python runs it. Checking the function's
# definition does not run its body; before, the import there counted as the subpackage
# possibly having run, and been changed, unseen, so everything it held was forgotten once it
# did run (`apps` was `Unknown`). An import reached in a call that runs, or in a loop, still
# counts so (see module_first_imported_in_a_call).
from top.apps import apps

reveal_type(apps)  # Apps
reveal_type(apps.ready)  # Literal[False]
