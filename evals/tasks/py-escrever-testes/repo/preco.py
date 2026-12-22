def aplicar_desconto(preco, percentual):
    if preco < 0 or not 0 <= percentual <= 100:
        raise ValueError("valor inválido")
    return round(preco * (100 - percentual) / 100, 2)
