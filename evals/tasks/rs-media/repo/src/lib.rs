pub fn media(valores: &[i64]) -> Option<f64> {
    let soma: i64 = valores.iter().sum();
    Some((soma / valores.len() as i64) as f64)
}
