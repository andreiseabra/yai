set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { carregarTodos } from './carregar.mjs';
test('t', async () => {
  const buscar = (id) => new Promise((r) => setTimeout(() => r(id * 10), 30 - id));
  assert.deepStrictEqual(await carregarTodos([1, 2, 3], buscar), [10, 20, 30]);
});
END
node --test yai_hidden.test.mjs
