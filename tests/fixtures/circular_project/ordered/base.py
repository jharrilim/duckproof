# Imported first, `base` binds `Database` before it imports `features`, which needs it: fine.
# But `features` imported first runs `base`, which then imports from `features` before
# `features` has bound anything.
Database = object


from ordered.features import Features


class Connection(Database):
    features = Features
