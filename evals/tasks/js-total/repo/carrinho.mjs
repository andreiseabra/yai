export function total(itens) {
  return itens.reduce((soma, item) => soma + item.preco, 0);
}
