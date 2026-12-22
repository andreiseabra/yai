set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use porta::{ErroPorta, parse_porta};
#[test]
fn t() {
    assert!(matches!(parse_porta(" 80 "), Ok(80)));
    assert!(matches!(parse_porta("  "), Err(ErroPorta::Vazio)));
    for ruim in ["0", "70000", "x", "-1"] {
        assert!(matches!(parse_porta(ruim), Err(ErroPorta::Invalida)), "{ruim}");
    }
}
END
cargo test --offline --quiet --test yai_hidden
