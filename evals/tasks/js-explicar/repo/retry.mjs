const REPETIR = new Set([429, 502, 503]);

export async function pedir(url) {
  let resposta;
  for (let tentativa = 0; tentativa < 4; tentativa++) {
    resposta = await fetch(url);
    if (!REPETIR.has(resposta.status)) break;
  }
  return resposta;
}
