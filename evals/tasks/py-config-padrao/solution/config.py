import copy

PADRAO = {"tags": [], "limite": {"max": 10}}


def nova_config(extra=None):
    config = copy.deepcopy(PADRAO)
    config.update(extra or {})
    return config
