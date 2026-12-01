# `map` and `filter` are lazy: the function runs when the result is consumed, if it is. The
# checker follows the function where `map(...)` is written and reports its failure there.
def name_of(item):
    return item.name


pending = map(name_of, [None])        # pycheck: error[type::failing-call] this call fails: `None` has no attribute `name`.  Python: nothing is called, no raise
kept = filter(name_of, [None])        # pycheck: error[type::failing-call].  Python: no raise
print("still running")
