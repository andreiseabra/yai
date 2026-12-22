#!/bin/sh
# Installs Yai on Linux and macOS.
#
#   curl -fsSL https://github.com/andreiseabra/yai/releases/latest/download/install.sh | sh
#
# YAI_BIN_DIR   where to put it (default: ~/.local/bin)
# YAI_BASE_URL  where to download from (default: the latest release)
set -eu

main() {
    base=${YAI_BASE_URL:-https://github.com/andreiseabra/yai/releases/latest/download}
    bin=${YAI_BIN_DIR:-$HOME/.local/bin}
    case "$(uname -s) $(uname -m)" in
        "Linux x86_64") target=x86_64-unknown-linux-gnu ;;
        "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-gnu ;;
        "Darwin arm64") target=aarch64-apple-darwin ;;
        *) fail "sem binário para $(uname -s) $(uname -m) / no binary for this system" ;;
    esac
    name=yai-$target
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    download "$base/$name" "$work/$name"
    download "$base/SHA256SUMS" "$work/SHA256SUMS"
    wanted=$(awk -v name="$name" '$2 == name { print $1 }' "$work/SHA256SUMS")
    if command -v sha256sum >/dev/null 2>&1; then
        found=$(sha256sum "$work/$name" | awk '{ print $1 }')
    else
        found=$(shasum -a 256 "$work/$name" | awk '{ print $1 }')
    fi
    [ -n "$wanted" ] && [ "$wanted" = "$found" ] ||
        fail "o arquivo baixado não confere / the download does not match"

    mkdir -p "$bin"
    chmod 755 "$work/$name"
    mv -f "$work/$name" "$bin/yai"
    echo "Yai instalada em / installed in $bin/yai"
    case ":$PATH:" in
        *":$bin:"*) ;;
        *) echo "Adicione ao PATH / add to your PATH: export PATH=\"$bin:\$PATH\"" ;;
    esac
}

download() {
    case "$1" in
        # Never follow a redirect away from HTTPS.
        https://*) curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL "$1" -o "$2" ;;
        *) curl -fsSL "$1" -o "$2" ;;
    esac
}

fail() {
    echo "yai: $1" >&2
    exit 1
}

# Nothing runs unless the whole script arrived.
main "$@"
