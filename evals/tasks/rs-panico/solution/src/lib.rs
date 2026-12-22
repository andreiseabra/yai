pub fn primeira_palavra(texto: &str) -> &str {
    texto.split(' ').next().unwrap_or("")
}
