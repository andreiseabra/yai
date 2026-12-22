set -e
[ "$(grep -v '^ *#' pedido.py | grep -c '0\.02')" = "1" ]
cat > yai_hidden_test.py <<'END'
import unittest
from pedido import calcular_frete, total_app, total_loja
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(calcular_frete(100), 17)
        self.assertEqual(calcular_frete(200), 0)
        self.assertEqual(total_loja([100]), 117)
        self.assertEqual(total_app([100]), 111.15)
        self.assertEqual(total_app([200]), 190)
unittest.main()
END
python3 -B yai_hidden_test.py
