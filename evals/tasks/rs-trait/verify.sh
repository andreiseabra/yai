set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use formas::*;
#[test]
fn t() {
    let v: Vec<Box<dyn Forma>> = vec![
        Box::new(Circulo { raio: 1.0 }),
        Box::new(Retangulo { largura: 2.0, altura: 3.0 }),
    ];
    assert!((total(&v) - (std::f64::consts::PI + 6.0)).abs() < 1e-9);
    assert_eq!(v[1].area(), 6.0);
}
END
cargo test --offline --quiet --test yai_hidden
