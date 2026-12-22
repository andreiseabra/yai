pub enum Forma {
    Circulo(f64),
    Retangulo(f64, f64),
}

pub fn total(formas: &[Forma]) -> f64 {
    formas
        .iter()
        .map(|f| match f {
            Forma::Circulo(r) => std::f64::consts::PI * r * r,
            Forma::Retangulo(l, a) => l * a,
        })
        .sum()
}
