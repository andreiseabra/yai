function validarEmail(email) {
  return /^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email);
}

export function cadastrar(email) {
  return validarEmail(email) ? "ok" : "erro";
}
