from __future__ import annotations

import typing
import typing as t
from typing import TYPE_CHECKING, Optional

from missing_library import unseen

from .doc import Document

reveal_type(TYPE_CHECKING)
reveal_type(typing.TYPE_CHECKING)

if TYPE_CHECKING:
    from . import doc
    from .app import App
    from .app import App as Application
    from .shared import Reexported

if t.TYPE_CHECKING:
    import pkg.keys

if TYPE_CHECKING:
    from .doc import Document as Page
else:
    Page = object


class Buffer:
    kept: Application

    def __init__(self, app: App):
        self.app = app
        self.document = Document()

    def uses(self):
        self.app.run()
        self.kept.run()
        self.document.text(1)

    def imports_too(self, app: App):
        from .app import App

        app.run()
        return App()


def quoted(app: "App", perhaps: Optional[App]):
    reveal_type(app)
    app.run()
    if perhaps is not None:
        perhaps.run()


def through_a_module(document: doc.Document, keys: pkg.keys.Keys):
    document.text(1)
    keys.press(1)


def both_ways(page: Page):
    page.text(1)


def exported(app: Reexported):
    app.run()


def returned() -> App:
    return unseen()


returned().run()
