import unittest

from estoque.modelo import Produto
from estoque.servico import entrada


class T(unittest.TestCase):
    def test_historicos_separados(self):
        a, b = Produto("a"), Produto("b")
        entrada(a, 1)
        self.assertEqual(b.historico, [])
