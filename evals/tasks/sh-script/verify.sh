set -e
dir=$(mktemp -d)
mkdir -p "$dir/a b/c"
touch "$dir/um.txt" "$dir/a b/dois dois.txt" "$dir/a b/c/tres.txt" "$dir/a b/x.md"
run=sh
if head -n1 contar.sh | grep -q bash; then run=bash; fi
[ "$($run contar.sh "$dir" | tr -d "[:space:]")" = "3" ]
touch "$dir/a b/atxt" "$dir/a b/quatro.txt"
[ "$($run contar.sh "$dir" | tr -d "[:space:]")" = "4" ]
rm -rf "$dir"
