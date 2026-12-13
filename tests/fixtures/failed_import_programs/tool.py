# A program that imports the models before the registry is ready: the class statement raises,
# and so does the import, which ends this program. Nothing after it runs.
import models

reveal_type(models.Article)
