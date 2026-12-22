import { validarEmail } from "./validacao.mjs";

export function cadastrar(email) {
  return validarEmail(email) ? "ok" : "erro";
}
