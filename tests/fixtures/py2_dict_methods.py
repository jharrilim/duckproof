# Python 2 code: `dict` has `has_key` and `iteritems` there, which typeshed's stub (Python 3's)
# does not list. A dict subclass finds them before its `__getattr__` is asked, as peewee's
# `attrdict` does, so they are not reported missing. (The ground-truth harness does not run this
# file.)
class attrdict(dict):
    def __getattr__(self, attr):
        try:
            return self[attr]
        except KeyError:
            raise AttributeError(attr)


a = attrdict(x=1)
if a.has_key("x"):
    print "yes"
for k, v in a.iteritems():
    print k, v
