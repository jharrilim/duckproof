# `sys.stdout` is what the file sets it to, which may take more than a file does.
import sys


class Tee:
    def write(self, text, extra=None):
        return None


sys.stdout = Tee()
sys.stdout.write("a", extra=1)
sys.stderr.write("a", extra=1)
