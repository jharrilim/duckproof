import shared

# This file never imports `a_writer`.
reveal_type(shared.is_on())
if shared.is_on():
    reveal_type("on")
else:
    reveal_type("off")
reveal_type(hasattr(shared.Box(), "extra"))
