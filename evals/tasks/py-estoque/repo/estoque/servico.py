def entrada(produto, n):
    produto.quantidade += n
    produto.historico.append(("entrada", n))


def saida(produto, n):
    if n > produto.quantidade:
        raise ValueError("estoque insuficiente")
    produto.quantidade -= n
    produto.historico.append(("saida", n))
