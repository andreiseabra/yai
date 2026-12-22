set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { render } from './comentario.mjs';
test('t', async () => {
  const out = render({ autor: '<i>a" onmouseover="x', texto: '<img src=x> & ok' });
  assert.ok(!out.includes('<img'));
  assert.ok(!out.includes('<i>'));
  assert.ok(!out.includes('" onmouseover="'));
  assert.ok(out.includes('&amp; ok'));
  assert.strictEqual(render({ autor: 'Ana', texto: 'oi' }), '<li title="Ana"><b>Ana</b>: oi</li>');
});
END
node --test yai_hidden.test.mjs
