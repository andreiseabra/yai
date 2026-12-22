set -e
[ "$(grep -o '\.filter(' relatorio.ts | wc -l)" -eq 1 ]
[ "$(grep -o 'ativosPorRegiao(' relatorio.ts | wc -l)" -ge 3 ]
cat > yai_hidden.test.ts <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { ativosPorRegiao, contar, somar, nomes } from './relatorio.ts';
test('t', async () => {
  const c = [{ nome: 'a', regiao: 's', ativo: true, gasto: 2 }, { nome: 'b', regiao: 's', ativo: false, gasto: 9 }, { nome: 'c', regiao: 'n', ativo: true, gasto: 5 }, { nome: 'd', regiao: 's', ativo: true, gasto: 3 }];
  assert.strictEqual(ativosPorRegiao(c, 's').length, 2);
  assert.strictEqual(contar(c, 's'), 2);
  assert.strictEqual(somar(c, 's'), 5);
  assert.deepStrictEqual(nomes(c, 's'), ['a', 'd']);
});
END
node --experimental-strip-types --no-warnings --test yai_hidden.test.ts
