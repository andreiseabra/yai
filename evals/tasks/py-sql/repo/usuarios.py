def buscar(conexao, nome):
    sql = f"SELECT id, nome FROM usuarios WHERE nome = '{nome}' ORDER BY id"
    return conexao.execute(sql).fetchall()
