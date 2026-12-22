from dataclasses import dataclass

ENVIADOS = []


@dataclass
class Mensagem:
    destino: str
    assunto: str
    corpo: str
    urgente: bool = False


def enviar(m):
    prefixo = "[URGENTE] " if m.urgente else ""
    ENVIADOS.append((m.destino, prefixo + m.assunto, m.corpo))
