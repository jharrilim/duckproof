# Asked for any name it does not have.
def __getattr__(name):
    return name
