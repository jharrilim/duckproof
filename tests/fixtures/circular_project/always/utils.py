from always.models import DEFAULT_TITLE


def slugify(title):
    return (title or DEFAULT_TITLE).lower()
