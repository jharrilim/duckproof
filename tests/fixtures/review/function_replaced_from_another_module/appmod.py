def load(conn):
    return conn.cursor()
def run(conn):
    return load(conn)
def label():
    return "s"
def labelled():
    return label()
