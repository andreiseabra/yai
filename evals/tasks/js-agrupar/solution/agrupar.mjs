export function agruparPor(lista, chave) {
  const grupos = {};
  for (const item of lista) (grupos[item[chave]] ??= []).push(item);
  return grupos;
}
