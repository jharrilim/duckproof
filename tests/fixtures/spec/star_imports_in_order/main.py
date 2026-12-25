# 5.4.2, 7.11: importing a submodule binds it in its package, `from package import *` copies that name
# too, and of two star imports that give one name the last is what a function reads when it runs.
import pack

reveal_type(pack.use())  # expect: Literal["second"]
reveal_type(pack.part.only_in_second())  # expect: Literal["second"]
reveal_type(pack.part.__name__)  # expect: Literal["pack.second.part"]
