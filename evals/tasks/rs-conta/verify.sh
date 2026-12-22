set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use banco::*;
#[test]
fn t() {
    let mut c = Contas::from([(1, 10), (2, 0)]);
    assert_eq!(transferir(&mut c, 1, 9, 5), Err(Erro::Desconhecida));
    assert_eq!(transferir(&mut c, 9, 1, 5), Err(Erro::Desconhecida));
    assert_eq!(transferir(&mut c, 1, 2, 11), Err(Erro::Saldo));
    assert_eq!(transferir(&mut c, 1, 1, 1), Err(Erro::Mesma));
    assert_eq!((c[&1], c[&2]), (10, 0));
    assert_eq!(transferir(&mut c, 1, 2, 10), Ok(()));
    assert_eq!((c[&1], c[&2]), (0, 10));
}
END
cargo test --offline --quiet --test yai_hidden
