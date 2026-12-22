const escapar = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`.replace("&#38;", "&amp;"));

export function render({ autor, texto }) {
  return `<li title="${escapar(autor)}"><b>${escapar(autor)}</b>: ${escapar(texto)}</li>`;
}
