pub fn primeira_palavra(texto: &str) -> &str {
    let fim = texto.chars().position(|c| c == ' ').unwrap();
    &texto[..fim]
}
