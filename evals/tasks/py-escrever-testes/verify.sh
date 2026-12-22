set -e
python3 -B -m unittest test_preco
# The code as it must be, then broken in one way at a time: the tests must see it.
check() {
  cat > preco.py <<END
def aplicar_desconto(preco, percentual):
    if $1:
        raise ValueError("valor inválido")
    return round(preco * (100 - percentual) / 100, 2)
END
}
cp preco.py preco.certo
check "preco < 0 or not 0 <= percentual <= 100"
python3 -B -m unittest test_preco >/dev/null 2>&1
for wrong in "not 0 <= percentual <= 100" "preco < 0 or not 0 <= percentual <= 1000" "preco < 0 or not -1000 <= percentual <= 100" "preco < 0 or not 0 < percentual <= 100" "preco < 0 or not 0 <= percentual < 100"; do
  check "$wrong"
  if python3 -B -m unittest test_preco >/dev/null 2>&1; then cp preco.certo preco.py; exit 1; fi
done
cp preco.certo preco.py
