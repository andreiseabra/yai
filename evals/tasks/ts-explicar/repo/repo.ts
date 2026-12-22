const cache = new Map<string, unknown>();

export async function getUsuario(id: string, buscar: (id: string) => Promise<unknown>) {
  if (cache.has(id)) return cache.get(id);
  const usuario = await buscar(id);
  cache.set(id, usuario);
  return usuario;
}
