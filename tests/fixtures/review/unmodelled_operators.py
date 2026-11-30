class V:
    def __init__(self):
        self.n = 0
    def __contains__(self, x):
        self.n = "c"
        return True
    def __radd__(self, o):
        self.n = "r"
        return 1
    def __iadd__(self, o):
        self.n = "i"
        return self
v = V()
1 in v
reveal_type(v.n)
w = V()
1 + w
reveal_type(w.n)
u = V()
u += 1
reveal_type(u.n)
class W:
    def __init__(self):
        self.n = 0
    def __getitem__(self, k):
        self.n = "g"
    def __mod__(self, o):
        self.n = "m"
    def __eq__(self, o):
        self.n = "e"
        return True
    def __delitem__(self, k):
        self.n = "d"
a = W(); a[1:2]; reveal_type(a.n)
b = W(); b % 2; reveal_type(b.n)
c = W(); 1 in [c]; reveal_type(c.n)
e = W()
del e[0]
reveal_type(e.n)
nums = [1, 2]
3 in nums
reveal_type(nums)
