# Each program runs the body of a module it imports in its own process (5.3.1, 9.1): what
# `models.py` did in `first.py`, where the registry may have held anything, is not what it does
# here, where nothing unknown has happened.
import models
import views
from constants import LIMIT
from registry import REGISTRY

reveal_type(models.Article)  # expect: type[Article]
reveal_type(models.Article.size)  # expect: Literal[3]
reveal_type(REGISTRY.models["article"])  # expect: type[Article]
reveal_type(REGISTRY.models["article"] is models.Article)  # expect: Literal[True]
reveal_type(len(REGISTRY.models))  # expect: Literal[1]
# A module that ran in an earlier program and imports one run again here sees this run's class.
reveal_type(views.article_class() is models.Article)  # expect: Literal[True]
reveal_type(views.Article is REGISTRY.models["article"])  # expect: Literal[True]
reveal_type(views.DEFAULT is models.DEFAULT)  # expect: Literal[True]
reveal_type(LIMIT)  # expect: Literal[10]
