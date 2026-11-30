st = {1}
same = st
st |= {"s"}
reveal_type(same)
st -= {1}
reveal_type(same)

dc = {1: 1}
same_dc = dc
dc |= {"s": "s"}
reveal_type(same_dc)
