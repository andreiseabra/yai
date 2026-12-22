set -e
grep -qiE "LRU|menos recentemente|least recently" RESPOSTA.md
grep -q "37" RESPOSTA.md
