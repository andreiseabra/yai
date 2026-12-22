export class FilaPrioridade<T> {
  itens: { item: T; prioridade: number }[] = [];
  inserir(item: T, prioridade: number): void {
    const i = this.itens.findIndex((x) => x.prioridade < prioridade);
    this.itens.splice(i < 0 ? this.itens.length : i, 0, { item, prioridade });
  }
  remover(): T | undefined {
    return this.itens.shift()?.item;
  }
  get tamanho(): number {
    return this.itens.length;
  }
}
