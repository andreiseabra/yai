pub fn dobrar_maiores(valores: &mut Vec<i32>, limite: i32) {
    for i in 0..valores.len() {
        if valores[i] > limite {
            valores.push(valores[i] * 2);
        }
    }
}
