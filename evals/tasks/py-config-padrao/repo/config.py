PADRAO = {"tags": [], "limite": {"max": 10}}


def nova_config(extra={}):
    config = PADRAO.copy()
    config.update(extra)
    return config
