ENVIADOS = []


def enviar(destino, assunto, corpo, urgente=False):
    prefixo = "[URGENTE] " if urgente else ""
    ENVIADOS.append((destino, prefixo + assunto, corpo))
