# With `--why`, a chain that starts in another module starts where that module is imported,
# not at whatever was worked out before it ran.
import store


class Model(object):
    pass


reveal_type(store.shared)
