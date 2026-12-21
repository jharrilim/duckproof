from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .buffer import Buffer
    from missing_library import Missing


class Document:
    def text(self):
        return ""


def fill(buffer: "Buffer", missing: "Missing"):
    buffer.quoted()
    buffer.imports_too()
    missing.anything(1, 2)
