set -e
cat > yai_hidden_test.py <<'END'
import unittest
from vendas import ler_vendas
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(ler_vendas('produto,valor\n"Café, moído",10.5\nPão,2\n'), [("Café, moído", 10.5), ("Pão", 2.0)])
unittest.main()
END
python3 -B yai_hidden_test.py
