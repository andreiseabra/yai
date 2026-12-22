set -e
if grep -q "clone()\|to_vec()\|to_owned()" src/lib.rs; then exit 1; fi
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use lista::dobrar_maiores;
#[test]
fn t() {
    let mut v = vec![1, 5, 3, 8];
    dobrar_maiores(&mut v, 3);
    assert_eq!(v, [1, 5, 3, 8, 10, 16]);
}
END
cargo test --offline --quiet --test yai_hidden
