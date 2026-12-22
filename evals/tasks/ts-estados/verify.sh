set -e
cat > yai_hidden.test.ts <<'END'
import test from 'node:test';
import assert from 'node:assert';
import { avancar } from './pedido.ts';
test('t', async () => {
  const ok = [['novo','pagar','pago'],['novo','cancelar','cancelado'],['pago','enviar','enviado'],['pago','cancelar','estornado'],['enviado','entregar','entregue'],['enviado','devolver','estornado']];
  for (const [a, e, b] of ok) assert.strictEqual(avancar(a as any, e as any), b);
  for (const [a, e] of [['novo','enviar'],['entregue','cancelar'],['enviado','cancelar']]) assert.throws(() => avancar(a as any, e as any));
});
END
node --experimental-strip-types --no-warnings --test yai_hidden.test.ts
