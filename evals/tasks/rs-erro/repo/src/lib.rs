pub fn parse_porta(texto: &str) -> u16 {
    texto.trim().parse().unwrap()
}
