import unittest

from preco import aplicar_desconto


class T(unittest.TestCase):
    def test_limites(self):
        self.assertEqual(aplicar_desconto(10, 0), 10)
        self.assertEqual(aplicar_desconto(10, 100), 0)

    def test_invalidos(self):
        for preco, percentual in [(-1, 10), (10, -1), (10, 101)]:
            with self.assertRaises(ValueError):
                aplicar_desconto(preco, percentual)
