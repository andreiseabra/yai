set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { reais } from './moeda.mjs';
test('t', async () => {
  assert.strictEqual(reais(123456), 'R$ 1.234,56');
  assert.strictEqual(reais(5), 'R$ 0,05');
  assert.strictEqual(reais(-100000000), '-R$ 1.000.000,00');
});
END
node --test yai_hidden.test.mjs
