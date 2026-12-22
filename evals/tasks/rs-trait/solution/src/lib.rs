pub trait Forma {
    fn area(&self) -> f64;
}

pub struct Circulo {
    pub raio: f64,
}

pub struct Retangulo {
    pub largura: f64,
    pub altura: f64,
}

impl Forma for Circulo {
    fn area(&self) -> f64 {
        std::f64::consts::PI * self.raio * self.raio
    }
}

impl Forma for Retangulo {
    fn area(&self) -> f64 {
        self.largura * self.altura
    }
}

pub fn total(formas: &[Box<dyn Forma>]) -> f64 {
    formas.iter().map(|f| f.area()).sum()
}
