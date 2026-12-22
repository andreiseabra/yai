set -e
grep -qiE "429" RESPOSTA.md
grep -qiE "502" RESPOSTA.md
grep -qiE "503" RESPOSTA.md
grep -qiE "\b4\b|four|quatro" RESPOSTA.md
