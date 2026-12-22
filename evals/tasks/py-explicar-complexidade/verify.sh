set -e
grep -qiE 'O\(n ?(²|\^ ?2|\*\* ?2|\* ?n)\)|quadr(a|á)tic' RESPOSTA.md
grep -qiE "set|conjunto|hash|dicion" RESPOSTA.md
