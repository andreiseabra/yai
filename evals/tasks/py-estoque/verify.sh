set -e
python3 -B -m unittest teste_estoque
cat > yai_hidden_test.py <<'END'
import unittest
from estoque.modelo import Produto
from estoque.servico import entrada, saida
class T(unittest.TestCase):
    def test(self):
        a = Produto("x", 2)
        b = Produto("y")
        saida(a, 1)
        entrada(b, 3)
        self.assertEqual(a.historico, [("saida", 1)])
        self.assertEqual(b.historico, [("entrada", 3)])
        self.assertRaises(ValueError, saida, a, 9)
unittest.main()
END
python3 -B yai_hidden_test.py
