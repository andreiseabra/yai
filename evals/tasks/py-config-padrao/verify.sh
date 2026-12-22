set -e
cat > yai_hidden_test.py <<'END'
import unittest
from config import nova_config
class T(unittest.TestCase):
    def test(self):
        a = nova_config()
        a["tags"].append("x")
        a["limite"]["max"] = 1
        b = nova_config()
        self.assertEqual(b, {"tags": [], "limite": {"max": 10}})
        self.assertEqual(nova_config({"n": 2})["n"], 2)
unittest.main()
END
python3 -B yai_hidden_test.py
