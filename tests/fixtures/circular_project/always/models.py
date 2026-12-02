# `models` and `utils` import names from each other before they bind them: importing either
# first fails, so the package cannot be imported at all.
import sys

from always.utils import slugify


class Article(object):
    def __init__(self, title):
        self.slug = slugify(title)


# Reading another module out of `sys.modules` binds nothing here.
MAIN = sys.modules["__main__"]
DEFAULT_TITLE = "untitled"
