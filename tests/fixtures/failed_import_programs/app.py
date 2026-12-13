# Another program, which makes the registry ready first: the models import, and the
# metaclass, which the other program saw raise, makes the class here.
from registry import Base, apps

apps.populate()
from models import Article  # noqa: E402

reveal_type(Article.title)
reveal_type(type(Article))
reveal_type(Base)
