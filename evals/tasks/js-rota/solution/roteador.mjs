export function criarRoteador() {
  const rotas = [];
  return {
    add(padrao, handler) {
      rotas.push({ partes: padrao.split("/"), handler });
    },
    achar(caminho) {
      const pedido = caminho.split("/");
      const fixos = (r) => r.partes.filter((p) => !p.startsWith(":")).length;
      const serve = rotas
        .filter((r) => r.partes.length === pedido.length && r.partes.every((p, i) => p.startsWith(":") ? pedido[i] !== "" : p === pedido[i]))
        .sort((a, b) => fixos(b) - fixos(a))[0];
      if (!serve) return null;
      const params = {};
      serve.partes.forEach((p, i) => p.startsWith(":") && (params[p.slice(1)] = pedido[i]));
      return { handler: serve.handler, params };
    },
  };
}
