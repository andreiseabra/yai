set -e
cat > yai_hidden_test.py <<'END'
import unittest
from ordem import ordenar
class T(unittest.TestCase):
    def test(self):
        self.assertEqual(ordenar({"c": ["b"], "b": ["a"], "a": []}), ["a", "b", "c"])
        self.assertEqual(ordenar({"z": [], "y": ["z"], "a": ["z"]}), ["z", "a", "y"])
        self.assertEqual(ordenar({"x": ["w"]}), ["w", "x"])
        self.assertEqual(ordenar({}), [])
        self.assertRaises(ValueError, ordenar, {"a": ["b"], "b": ["a"]})
unittest.main()
END
python3 -B yai_hidden_test.py
