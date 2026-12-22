set -e
cat > yai_hidden.test.mjs <<'EOF'
import test from 'node:test';
import assert from 'node:assert';
import { total } from './carrinho.mjs';
test('t', () => {
  assert.strictEqual(total([{ preco: 5, quantidade: 3 }, { preco: 1, quantidade: 1 }]), 16);
  assert.strictEqual(total([]), 0);
});
EOF
node --test yai_hidden.test.mjs
