set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'EOF'
use media::media;
#[test]
fn t() {
    assert_eq!(media(&[]), None);
    assert_eq!(media(&[1, 2]), Some(1.5));
}
EOF
cargo test --offline --quiet --test yai_hidden
