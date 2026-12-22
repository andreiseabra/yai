set -e
mkdir -p tests
cat > tests/yai_hidden.rs <<'END'
use fizz::fizz;
#[test]
fn t() {
    assert_eq!([1, 3, 5, 15, 7].map(fizz), ["1", "Fizz", "Buzz", "FizzBuzz", "7"]);
}
END
cargo test --offline --quiet --test yai_hidden
