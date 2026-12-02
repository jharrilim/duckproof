# Python 2: a list comprehension's variable is bound in the scope around it.
def last_name(people):
    names = [person.name for person in people]
    print "found", len(names)
    return person.name


class C(object):
    vals = [v for v in range(3)]
    last = v


squares = [n * n for n in range(3)]
print n
