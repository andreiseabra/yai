set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use unicos::unicos;
#[test]
fn t() {
    assert_eq!(unicos(vec![3, 1, 3, 2, 1, 1]), vec![3, 1, 2]);
}
END
cargo test --offline --quiet --test yai_hidden
