set -e
grep -qiE "LRU|menos (usad[oa]s? )?recentemente|menos recentemente usad|há mais tempo|least recently" RESPOSTA.md
grep -qw "37" RESPOSTA.md
