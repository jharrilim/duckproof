# Extending a list with a collection known to hold nothing leaves it as it was. Before, what the
# list held became `Unknown`.
class Field(object):
    pass


field = Field()
defaults = {}
columns = [field]
columns.extend(set(defaults) - set(columns))
reveal_type(columns)
columns.extend([])
reveal_type(columns[0])
