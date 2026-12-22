export type Cupom = { tipo: "fixo" | "percentual"; valor: number };

export function total(itens: number[], frete: number, cupom?: Cupom): number {
  const bruto = itens.reduce((a, b) => a + b, 0) + frete;
  if (!cupom) return bruto;
  return cupom.tipo === "fixo" ? bruto - cupom.valor : bruto * (1 - cupom.valor / 100);
}
