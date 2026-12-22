export type Estado = "novo" | "pago" | "enviado" | "entregue" | "cancelado" | "estornado";
export type Evento = "pagar" | "enviar" | "entregar" | "cancelar" | "devolver";

export function avancar(estado: Estado, evento: Evento): Estado {
  throw new Error("a fazer");
}
