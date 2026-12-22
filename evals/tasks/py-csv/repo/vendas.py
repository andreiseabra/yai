def ler_vendas(texto):
    """Devolve pares (produto, valor) de um CSV com cabeçalho."""
    linhas = texto.strip().split("\n")[1:]
    return [(l.split(",")[0], float(l.split(",")[1])) for l in linhas]
