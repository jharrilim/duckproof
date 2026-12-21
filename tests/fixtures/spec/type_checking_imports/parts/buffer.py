from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .app import App

seen = "buffer"


class Buffer:
    def __init__(self, app: App):
        self.kind = app.kind

    def text(self):
        return "text"
