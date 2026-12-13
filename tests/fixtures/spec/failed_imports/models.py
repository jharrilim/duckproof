from registry import Model, registry

registry.runs += 1


class Early:
    pass


if registry.first is None:
    registry.first = Early


class Article(Model):
    title = "first"


after = "ran"
