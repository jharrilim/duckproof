print "py2"
nums = [1, 2]
doubled = list(n * 2 for n in nums,)
reveal_type(doubled)
total = max(n + 1 for n in nums,)
reveal_type(total)
