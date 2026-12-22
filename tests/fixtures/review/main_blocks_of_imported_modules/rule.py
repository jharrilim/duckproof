# Imported by `app.py`, and runnable as the program too (`python -m rule`): there its
# `__name__` is `"__main__"` and the block runs, so what it calls is checked.
class Rule:
    def __init__(self, title):
        self.title = title


if __name__ == "__main__":
    from console import Console

    console = Console()
    console.print(Rule("x"), width=4)
