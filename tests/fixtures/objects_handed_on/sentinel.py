from typing import Any


class _MissingSentinel:
    pass


MISSING: Any = _MissingSentinel()
NOT_ANY: object = _MissingSentinel()
