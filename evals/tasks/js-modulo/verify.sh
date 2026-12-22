set -e
if grep -q "function validarEmail" app.mjs; then exit 1; fi
grep -q "validacao\.mjs" app.mjs
if grep -qE "validarEmail *=" app.mjs; then exit 1; fi
cat > yai_hidden.test.mjs <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { cadastrar } from './app.mjs';
import { validarEmail } from './validacao.mjs';
test('t', async () => {
  assert.strictEqual(cadastrar('a@b.co'), 'ok');
  assert.strictEqual(cadastrar('a b@c.d'), 'erro');
  assert.strictEqual(validarEmail('a@b'), false);
});
END
node --test yai_hidden.test.mjs
