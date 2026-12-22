set -e
grep -qiE "O\(n(²|\^2|\*n| ?\* ?n)\)|quadr[aá]tic" RESPOSTA.md
grep -qiE "set|conjunto|hash|dicion" RESPOSTA.md
