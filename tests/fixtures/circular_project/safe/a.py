# Cycles that load whichever module runs first: what is imported is bound before the import
# that closes the circle, a submodule is imported rather than read, an import is in a function
# or under `TYPE_CHECKING`.
def helper():
    from safe.b import late
    return late()


from safe import b


LATE = "bound after `b` has run"
