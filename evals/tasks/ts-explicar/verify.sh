set -e
grep -qiE "await|ass(i|í)ncron|antes de (o|a) .*(terminar|resolver|voltar)|in.?flight|em andamento|race|concorr" RESPOSTA.md
grep -qiE "promis|promessa|pendente|pending|em andamento|em voo|in.?flight|lock|mutex" RESPOSTA.md
