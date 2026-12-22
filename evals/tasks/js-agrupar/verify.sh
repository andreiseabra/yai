set -e
cat > yai_hidden.test.mjs <<'EOF'
import test from 'node:test';
import assert from 'node:assert';
import { agruparPor } from './agrupar.mjs';
test('t', () => {
  const a = { t: 'x', n: 1 }, b = { t: 'y', n: 2 }, c = { t: 'x', n: 3 };
  assert.deepStrictEqual({ ...agruparPor([a, b, c], 't') }, { x: [a, c], y: [b] });
  assert.deepStrictEqual({ ...agruparPor([], 't') }, {});
});
EOF
node --test yai_hidden.test.mjs
