export type Estado = "novo" | "pago" | "enviado" | "entregue" | "cancelado" | "estornado";
export type Evento = "pagar" | "enviar" | "entregar" | "cancelar" | "devolver";

const TABELA: Record<string, Estado> = {
  "novo pagar": "pago",
  "novo cancelar": "cancelado",
  "pago enviar": "enviado",
  "pago cancelar": "estornado",
  "enviado entregar": "entregue",
  "enviado devolver": "estornado",
};

export function avancar(estado: Estado, evento: Evento): Estado {
  const novo = TABELA[`${estado} ${evento}`];
  if (!novo) throw new Error("transição inválida");
  return novo;
}
