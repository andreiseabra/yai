set -e
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { criarRoteador } from './roteador.mjs';
test('t', async () => {
  const r = criarRoteador();
  r.add('/u/:id', 'um');
  r.add('/u/novo', 'novo');
  r.add('/u/:id/posts/:post', 'post');
  assert.strictEqual(r.achar('/u/novo').handler, 'novo');
  const um = r.achar('/u/7');
  assert.strictEqual(um.handler, 'um');
  assert.deepStrictEqual({ ...um.params }, { id: '7' });
  assert.deepStrictEqual({ ...r.achar('/u/7/posts/2').params }, { id: '7', post: '2' });
  assert.strictEqual(r.achar('/u'), null);
  assert.strictEqual(r.achar('/u/7/x'), null);
});
END
node --test yai_hidden.test.mjs
