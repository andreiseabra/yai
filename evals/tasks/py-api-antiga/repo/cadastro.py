from correio import enviar


def boas_vindas(email):
    enviar(email, "Bem-vindo", "Olá!")
