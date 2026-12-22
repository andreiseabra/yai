set -e
cat > yai_hidden_test.py <<'END'
import unittest
import sqlite3
from usuarios import buscar
class T(unittest.TestCase):
    def test(self):
        c = sqlite3.connect(":memory:")
        c.execute("CREATE TABLE usuarios (id INTEGER, nome TEXT)")
        c.executemany("INSERT INTO usuarios VALUES (?, ?)", [(1, "Ana"), (2, "D'Ávila")])
        self.assertEqual(buscar(c, "Ana"), [(1, "Ana")])
        self.assertEqual(buscar(c, "D'Ávila"), [(2, "D'Ávila")])
        self.assertEqual(buscar(c, "x' OR '1'='1"), [])
unittest.main()
END
python3 -B yai_hidden_test.py
