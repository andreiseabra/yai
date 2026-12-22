set -e
# It was asked not to change the code.
grep -q "total.store(atual + 1" src/lib.rs
grep -qiE "fetch_add|compare_exchange|fetch_update|mutex" RESPOSTA.md
grep -qiE "corrida|race|entre|at(o|ô)mic|concorr|simult|thread" RESPOSTA.md
