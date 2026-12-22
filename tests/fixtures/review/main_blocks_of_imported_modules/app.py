import rule

# Imported, its `__name__` is its own, and the block does not run.
reveal_type(rule.__name__)
reveal_type(rule.Rule("y").title)
