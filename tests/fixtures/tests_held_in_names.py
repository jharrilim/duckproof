# A name holding what a test gave narrows as the test would: no warning that `None` is passed
# where the test has ruled it out.
_QUOTES = {'"': '"', "«": "»"}


class ExpectedClosingQuote(Exception):
    def __init__(self, close_quote: str) -> None:
        super().__init__(close_quote)


def read_quoted(current, at_end):
    close_quote = _QUOTES.get(current)
    is_quoted = bool(close_quote)
    if at_end:
        if is_quoted:
            raise ExpectedClosingQuote(close_quote)  # fine
        return ""
    return current


def read_rebound(current, at_end):
    close_quote = _QUOTES.get(current)
    is_quoted = bool(close_quote)
    close_quote = None
    if at_end and is_quoted:
        raise ExpectedClosingQuote(close_quote)  # warning: None is passed
    return current
