use limite::limitar;

#[test]
fn faixas() {
    assert_eq!(limitar(-5, 0, 10), 0);
    assert_eq!(limitar(5, 0, 10), 5);
    assert_eq!(limitar(15, 0, 10), 10);
    assert_eq!(limitar(0, 0, 10), 0);
    assert_eq!(limitar(10, 0, 10), 10);
}
