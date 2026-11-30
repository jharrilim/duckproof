class CheckRegistry(object):
    def __init__(self):
        self.registered_checks = []
        self.deployment_checks = []

    def register(self, check=None, *tags, **kwargs):
        kwargs.setdefault('deploy', False)

        def inner(check):
            check.tags = tags
            if kwargs['deploy']:
                if check not in self.deployment_checks:
                    self.deployment_checks.append(check)
            elif check not in self.registered_checks:
                self.registered_checks.append(check)
            return check

        if callable(check):
            return inner(check)
        else:
            if check:
                tags += (check, )
            return inner


registry = CheckRegistry()
register = registry.register
reveal_type(register)


@register("a", deploy=True)
def one(app_configs, **kwargs):
    return []


reveal_type(register)
reveal_type(register("a"))


@register("a", deploy=True)
def two(app_configs, **kwargs):
    return []

reveal_type(register("a"))
reveal_type(two)
reveal_type(registry)
