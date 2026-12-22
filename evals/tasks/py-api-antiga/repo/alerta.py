from correio import enviar


def avisar(email, falha):
    enviar(email, "Falha", falha, urgente=True)
