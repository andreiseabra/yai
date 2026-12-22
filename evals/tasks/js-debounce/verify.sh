set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { debounce } from './debounce.mjs';
test('t', async () => {
  const seen = [];
  const d = debounce((x) => seen.push(x), 40);
  d(1); d(2); d(3);
  assert.deepStrictEqual(seen, []);
  await new Promise((r) => setTimeout(r, 120));
  assert.deepStrictEqual(seen, [3]);
  d(4);
  await new Promise((r) => setTimeout(r, 120));
  assert.deepStrictEqual(seen, [3, 4]);
});
END
node --test yai_hidden.test.mjs
