def tem_repetido(itens):
    for i, a in enumerate(itens):
        if a in itens[i + 1:]:
            return True
    return False
