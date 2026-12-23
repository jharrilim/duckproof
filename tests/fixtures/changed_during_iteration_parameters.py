# A loop over `**kwargs`, a new dict of its own (8.7), or over a parameter declared a dict, whose
# body changes the dict's size: the loop's next step raises `RuntimeError`.


def merge(config, **kwargs):
    for key in kwargs.keys():
        if key in config:
            config[key] = kwargs.pop(key)  # warning: may change the size
    return config


def strip_all(**kwargs):
    for key in kwargs:
        del kwargs[key]  # error


def replace_params(path: str, path_params: dict[str, str]) -> str:
    for key, value in path_params.items():
        if "{" + key + "}" in path:
            path = path.replace("{" + key + "}", value)
            path_params.pop(key)  # warning: declared a dict
    return path


def strip_copy(**kwargs):
    for key in list(kwargs):
        del kwargs[key]  # fine: a copy


def merge_copy(config, **kwargs):
    for key in list(kwargs.keys()):
        if key in config:
            config[key] = kwargs.pop(key)  # fine
    return config


def collect(*args):
    args.append(None)  # warning: a tuple has no `append`
    return args
