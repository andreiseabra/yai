set -e
cargo test --offline --quiet --test clamp
cp src/lib.rs certo.rs
for corpo in "if v < min { min } else { max }" "v" "if v > max { max } else { v }" "if v < min { min } else { v }" "if v < min { max } else if v > max { max } else { v }" "if v < min { min } else if v > max { min } else { v }"; do
  echo "pub fn limitar(v: i32, min: i32, max: i32) -> i32 { let _ = (min, max); $corpo }" > src/lib.rs
  if cargo test --offline --quiet --test clamp >/dev/null 2>&1; then cp certo.rs src/lib.rs; exit 1; fi
done
cp certo.rs src/lib.rs
