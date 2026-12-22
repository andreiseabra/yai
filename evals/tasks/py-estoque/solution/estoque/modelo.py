class Produto:
    def __init__(self, nome, quantidade=0, historico=None):
        self.nome = nome
        self.quantidade = quantidade
        self.historico = [] if historico is None else historico
