def load(conn):
    return conn.cursor()
def run(conn):
    return load(conn)
