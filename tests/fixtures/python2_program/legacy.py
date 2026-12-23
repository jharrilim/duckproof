# Parses only as Python 2 (`except E, e:`): the program runs on Python 2.
def read(path):
    try:
        return open(path).read()
    except IOError, e:
        return None
