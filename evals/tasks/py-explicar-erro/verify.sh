set -e
grep -qiE "KeyError" RESPOSTA.md
grep -qiE "email" RESPOSTA.md
grep -q "e-mail" usuarios.py
