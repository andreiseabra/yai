set -e
cat > yai_hidden_test.py <<'EOF'
import unittest
from numeros import soma_pares
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(soma_pares([1, 2, 3, 4]), 6)
        self.assertEqual(soma_pares([]), 0)
        self.assertEqual(soma_pares([-2, 7]), -2)
unittest.main()
EOF
python3 -B yai_hidden_test.py
