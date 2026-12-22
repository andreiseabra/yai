def total_loja(itens):
    subtotal = sum(itens)
    frete = 0 if subtotal >= 200 else 15 + subtotal * 0.02
    return round(subtotal + frete, 2)


def total_app(itens):
    subtotal = sum(itens)
    frete = 0 if subtotal >= 200 else 15 + subtotal * 0.02
    return round((subtotal + frete) * 0.95, 2)
