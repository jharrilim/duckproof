# On Python 2, `map`, `filter` and `zip` give lists, which can be gone through more than once. (The
# ground-truth harness does not run this file.)
def f(packages, annotation):
    annotations = map(lambda a: a.upper(), annotation.split(","))
    for package in packages:
        for a in annotations:
            print package, a
