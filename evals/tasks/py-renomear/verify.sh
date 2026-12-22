set -e
if grep -rnw "calc" --include="*.py" .; then exit 1; fi
cat > yai_hidden_test.py <<'EOF'
import unittest
from formas import area_do_circulo
from relatorio import linha
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(linha(1), "3.14")
        self.assertAlmostEqual(area_do_circulo(2), 12.566370614)
unittest.main()
EOF
python3 -B yai_hidden_test.py
