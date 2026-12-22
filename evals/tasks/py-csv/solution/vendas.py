import csv
import io


def ler_vendas(texto):
    """Devolve pares (produto, valor) de um CSV com cabeçalho."""
    linhas = list(csv.reader(io.StringIO(texto.strip())))[1:]
    return [(l[0], float(l[1])) for l in linhas]
