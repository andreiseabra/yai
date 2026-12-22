pub fn dobrar_maiores(valores: &mut Vec<i32>, limite: i32) {
    for v in valores.iter() {
        if *v > limite {
            valores.push(v * 2);
        }
    }
}
