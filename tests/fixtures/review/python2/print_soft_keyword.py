import re


def show(value, pattern):
    print "value:", value
    print type(value)
    match = re.match(pattern, value)
    print match.group(0)
