from correio import Mensagem, enviar


def avisar(email, falha):
    enviar(Mensagem(email, "Falha", falha, urgente=True))
