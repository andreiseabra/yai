set -e
cat > yai_hidden_test.py <<'END'
import unittest
from datas import dias_uteis
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(dias_uteis("01/03/2027", "07/03/2027"), 5)
        self.assertEqual(dias_uteis("06/03/2027", "07/03/2027"), 0)
        self.assertEqual(dias_uteis("05/03/2027", "05/03/2027"), 1)
        self.assertEqual(dias_uteis("09/03/2027", "08/03/2027"), 0)
unittest.main()
END
python3 -B yai_hidden_test.py
