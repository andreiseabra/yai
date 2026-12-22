def buscar(conexao, nome):
    sql = "SELECT id, nome FROM usuarios WHERE nome = ? ORDER BY id"
    return conexao.execute(sql, (nome,)).fetchall()
