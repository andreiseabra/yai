pub fn unicos(mut valores: Vec<u32>) -> Vec<u32> {
    let mut vistos = std::collections::HashSet::new();
    valores.retain(|v| vistos.insert(*v));
    valores
}
