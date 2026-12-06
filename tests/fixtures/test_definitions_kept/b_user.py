# Checked after `a_tests`, which this file never imports.
from things import Thing

reveal_type(Thing("b"))
reveal_type(Thing("b").name)
