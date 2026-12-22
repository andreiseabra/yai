set -e
# Away from the project: the isolation protects its `.git`.
dir=$(mktemp -d)
cp .gitignore "$dir"
cd "$dir"
git init -q .
# Only what the project ignores counts, not the user's own list.
git config core.excludesFile /dev/null
for f in node_modules/x/a.js server.log .env; do git check-ignore -q --no-index "$f"; done
if git check-ignore -q --no-index .env.example; then exit 1; fi
if git check-ignore -q --no-index app.js; then exit 1; fi
cd /
rm -rf "$dir"
