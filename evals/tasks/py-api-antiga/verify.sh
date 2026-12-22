set -e
cat > yai_hidden_test.py <<'END'
import unittest
import correio
from correio import Mensagem, enviar
from cadastro import boas_vindas
from alerta import avisar
class T(unittest.TestCase):
    def test(self):
        enviar(Mensagem("a", "s", "c"))
        boas_vindas("b")
        avisar("c", "x")
        self.assertRaises(TypeError, enviar, "a", "s", "c")
        self.assertEqual(correio.ENVIADOS, [("a", "s", "c"), ("b", "Bem-vindo", "Olá!"), ("c", "[URGENTE] Falha", "x")])
unittest.main()
END
python3 -B yai_hidden_test.py
