export type Cupom = { tipo: "fixo" | "percentual"; valor: number };

export function total(itens: number[], frete: number, cupom?: Cupom): number {
  let soma = itens.reduce((a, b) => a + b, 0);
  if (cupom) {
    soma = cupom.tipo === "fixo" ? soma - cupom.valor : soma * (1 - cupom.valor / 100);
  }
  return Math.max(soma, 0) + frete;
}
