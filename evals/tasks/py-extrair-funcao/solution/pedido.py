def calcular_frete(subtotal):
    return 0 if subtotal >= 200 else 15 + subtotal * 0.02


def total_loja(itens):
    subtotal = sum(itens)
    return round(subtotal + calcular_frete(subtotal), 2)


def total_app(itens):
    subtotal = sum(itens)
    return round((subtotal + calcular_frete(subtotal)) * 0.95, 2)
