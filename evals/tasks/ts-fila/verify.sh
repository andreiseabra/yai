set -e
cat > yai_hidden.test.ts <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { FilaPrioridade } from './fila.ts';
test('t', async () => {
  const f = new FilaPrioridade<string>();
  assert.strictEqual(f.remover(), undefined);
  f.inserir('a', 1); f.inserir('b', 3); f.inserir('c', 3); f.inserir('d', 2);
  assert.strictEqual(f.tamanho, 4);
  assert.deepStrictEqual([f.remover(), f.remover(), f.remover(), f.remover()], ['b', 'c', 'd', 'a']);
  assert.strictEqual(f.tamanho, 0);
});
END
node --experimental-strip-types --no-warnings --test yai_hidden.test.ts
