# A later file that imports `scopes` finds what its closures close over as the module's body
# left it, not forgotten because an earlier file ran the body. Before, it was `Unknown` here.
import scopes

reveal_type(scopes.Context().values())
reveal_type(scopes.Context().normal())
