# `TYPE_CHECKING` is false when a program runs (typing), so what it guards never does: importing
# there makes no cycle, and its names are there for annotations only.
import pkg
from pkg.app import App, get_app
from pkg.buffer import Buffer

reveal_type(pkg.App)
reveal_type(get_app)
reveal_type(Buffer)
app = App()
reveal_type(app.buffer)
reveal_type(app.run(1))
