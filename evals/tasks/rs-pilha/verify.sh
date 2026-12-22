set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'EOF'
use pilha::Pilha;
#[test]
fn t() {
    let mut p = Pilha::default();
    assert_eq!((p.topo(), p.tamanho()), (None, 0));
    p.empilhar(3);
    assert_eq!((p.topo().map(|x| x.to_owned()), p.tamanho()), (Some(3), 1));
}
EOF
cargo test --offline --quiet --test yai_hidden
