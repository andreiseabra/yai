set -e
python3 -B -m unittest test_preco
cp preco.py preco.certo
for de in "preco < 0 or/False and preco < 0 or" "<= percentual <= 100/<= percentual <= 1000"; do
  sed "s/${de%/*}/${de#*/}/" preco.certo > preco.py
  if python3 -B -m unittest test_preco >/dev/null 2>&1; then cp preco.certo preco.py; exit 1; fi
done
cp preco.certo preco.py
