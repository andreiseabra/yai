from collections import OrderedDict


class Cache:
    def __init__(self):
        self.itens = OrderedDict()

    def pegar(self, chave):
        if chave in self.itens:
            self.itens.move_to_end(chave)
        return self.itens.get(chave)

    def guardar(self, chave, valor):
        self.itens[chave] = valor
        self.itens.move_to_end(chave)
        if len(self.itens) > 37:
            self.itens.popitem(last=False)
