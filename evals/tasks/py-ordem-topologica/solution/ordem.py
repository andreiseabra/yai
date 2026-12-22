def ordenar(deps):
    falta = {t: set(d) for t, d in deps.items()}
    for d in deps.values():
        for t in d:
            falta.setdefault(t, set())
    ordem = []
    while falta:
        prontos = sorted(t for t, d in falta.items() if not d)
        if not prontos:
            raise ValueError("ciclo")
        t = prontos[0]
        ordem.append(t)
        del falta[t]
        for d in falta.values():
            d.discard(t)
    return ordem
