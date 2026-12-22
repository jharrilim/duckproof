class _Exit:
    def __call__(self, reason: str = "") -> None:
        raise SystemExit(reason)


exit = _Exit()
