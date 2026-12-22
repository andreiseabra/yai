export async function carregarTodos(ids, buscar) {
  return Promise.all(ids.map((id) => buscar(id)));
}
