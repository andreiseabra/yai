from correio import Mensagem, enviar


def boas_vindas(email):
    enviar(Mensagem(email, "Bem-vindo", "Olá!"))
