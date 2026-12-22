pub enum ErroPorta {
    Vazio,
    Invalida,
}

pub fn parse_porta(texto: &str) -> Result<u16, ErroPorta> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Err(ErroPorta::Vazio);
    }
    match texto.parse() {
        Ok(0) | Err(_) => Err(ErroPorta::Invalida),
        Ok(porta) => Ok(porta),
    }
}
