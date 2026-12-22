export async function carregarTodos(ids, buscar) {
  const itens = [];
  ids.forEach(async (id) => {
    itens.push(await buscar(id));
  });
  return itens;
}
