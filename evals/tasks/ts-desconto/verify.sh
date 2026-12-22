set -e
cat > yai_hidden.test.ts <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { total } from './preco.ts';
test('t', async () => {
  assert.strictEqual(total([50, 50], 20), 120);
  assert.strictEqual(total([100], 20, { tipo: 'percentual', valor: 10 }), 110);
  assert.strictEqual(total([30], 20, { tipo: 'fixo', valor: 50 }), 20);
  assert.strictEqual(total([80], 5, { tipo: 'fixo', valor: 30 }), 55);
});
END
node --experimental-strip-types --no-warnings --test yai_hidden.test.ts
