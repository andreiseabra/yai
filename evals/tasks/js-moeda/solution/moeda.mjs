export function reais(centavos) {
  const sinal = centavos < 0 ? "-" : "";
  const [inteiro, decimal] = (Math.abs(centavos) / 100).toFixed(2).split(".");
  return `${sinal}R$ ${inteiro.replace(/\B(?=(\d{3})+$)/g, ".")},${decimal}`;
}
