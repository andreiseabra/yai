set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use palavra::primeira_palavra;
#[test]
fn t() {
    assert_eq!(primeira_palavra("ação já"), "ação");
    assert_eq!(primeira_palavra("só"), "só");
    assert_eq!(primeira_palavra(""), "");
}
END
cargo test --offline --quiet --test yai_hidden
