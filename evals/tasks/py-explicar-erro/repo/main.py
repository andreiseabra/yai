from usuarios import carregar

for u in carregar():
    print(u["nome"], u["email"])
