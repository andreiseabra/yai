set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { Emissor } from './emissor.mjs';
test('t', async () => {
  const e = new Emissor();
  const seen = [];
  e.once((v) => seen.push('a' + v));
  e.once((v) => seen.push('b' + v));
  e.on((v) => seen.push('c' + v));
  e.emit(1);
  e.emit(2);
  assert.deepStrictEqual(seen, ['a1', 'b1', 'c1', 'c2']);
});
END
node --test yai_hidden.test.mjs
