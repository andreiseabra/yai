export function total(itens) {
  return itens.reduce((soma, item) => soma + item.preco * item.quantidade, 0);
}
