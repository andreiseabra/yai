pub fn media(valores: &[i64]) -> Option<f64> {
    if valores.is_empty() {
        return None;
    }
    let soma: i64 = valores.iter().sum();
    Some(soma as f64 / valores.len() as f64)
}
