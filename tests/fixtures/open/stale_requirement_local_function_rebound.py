# What a parameter must provide is fixed when the function is defined, from the function it
# passes the parameter on to. For a module-level helper this is dropped if the helper is bound
# again; for a helper that is a LOCAL of an enclosing function it is not.
def build():
    def name_of(item):
        return item.name

    def describe(item):
        return name_of(item)          # `describe` is inferred to require `item.name` ...

    name_of = lambda item: "anonymous"    # ... but the helper is then replaced
    return describe(None)             # pycheck: error[type::duck-constraint] `None` cannot be passed as `item`: missing attribute `name`.  Python: returns "anonymous"


print(build())


def build2():
    def name_of(item):
        return item.name

    def describe(item):
        return name_of(item)

    def use_fallback():
        nonlocal name_of
        name_of = lambda item: "anonymous"

    use_fallback()
    return describe(None)             # pycheck: error[type::duck-constraint].  Python: returns "anonymous"


print(build2())


def build3(quiet):
    def name_of(item):
        return item.name

    def describe(item):
        return name_of(item)

    if quiet:
        def name_of(item):            # defined again, conditionally
            return "anonymous"

    return describe(None)             # pycheck: error[type::duck-constraint].  Python: returns "anonymous"


print(build3(True))
