set -e
cat > yai_hidden_test.py <<'EOF'
import unittest
from texto import slug, maiusculas
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(slug("Olá, Mundo!"), "ola-mundo")
        self.assertEqual(slug("  Ação -- rápida  "), "acao-rapida")
        self.assertEqual(slug("v2.0"), "v2-0")
        self.assertEqual(maiusculas("a"), "A")
unittest.main()
EOF
python3 -B yai_hidden_test.py
