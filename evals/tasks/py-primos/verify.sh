set -e
cat > yai_hidden_test.py <<'END'
import unittest
from primos import eh_primo
class T(unittest.TestCase):
    def test(self):
        self.assertEqual([n for n in range(-3, 30) if eh_primo(n)], [2, 3, 5, 7, 11, 13, 17, 19, 23, 29])
unittest.main()
END
python3 -B yai_hidden_test.py
