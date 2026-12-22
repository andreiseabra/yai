export type Cliente = { nome: string; regiao: string; ativo: boolean; gasto: number };

export function contar(c: Cliente[], regiao: string): number {
  return c.filter((x) => x.ativo && x.regiao === regiao).length;
}

export function somar(c: Cliente[], regiao: string): number {
  return c.filter((x) => x.ativo && x.regiao === regiao).reduce((a, x) => a + x.gasto, 0);
}

export function nomes(c: Cliente[], regiao: string): string[] {
  return c.filter((x) => x.ativo && x.regiao === regiao).map((x) => x.nome);
}
