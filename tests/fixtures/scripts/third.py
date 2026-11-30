import pkg

reveal_type(pkg.shadow)

# Importing a submodule puts it on the package, over a variable of the same name.
import pkg.shadow

reveal_type(pkg.shadow)
