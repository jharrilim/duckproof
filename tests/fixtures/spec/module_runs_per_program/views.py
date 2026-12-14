# Imports the models: in a program that runs `models.py` again, this module holds the class and
# the object that run made, the ones the program's registry and `models.py` hold.
from models import DEFAULT, Article


def article_class():
    return Article
