# Raises as it runs: importing it raises `ImportError`, and leaves it out of `sys.modules`.
raise ImportError("fails is not available here")
