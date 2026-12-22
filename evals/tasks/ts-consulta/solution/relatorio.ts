export type Cliente = { nome: string; regiao: string; ativo: boolean; gasto: number };

export function ativosPorRegiao(c: Cliente[], regiao: string): Cliente[] {
  return c.filter((x) => x.ativo && x.regiao === regiao);
}

export function contar(c: Cliente[], regiao: string): number {
  return ativosPorRegiao(c, regiao).length;
}

export function somar(c: Cliente[], regiao: string): number {
  return ativosPorRegiao(c, regiao).reduce((a, x) => a + x.gasto, 0);
}

export function nomes(c: Cliente[], regiao: string): string[] {
  return ativosPorRegiao(c, regiao).map((x) => x.nome);
}
