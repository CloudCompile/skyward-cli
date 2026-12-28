#!/usr/bin/env bash
# Install skyward: build the Rust release binary and link it into ~/.local/bin.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="${SKYWARD_BIN:-$HOME/.local/bin}"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
if [ ! -x "$CARGO" ]; then
    CARGO="$(command -v cargo)"
fi

"$CARGO" build --release --manifest-path "$HERE/Cargo.toml"
install -Dm755 "$HERE/target/release/skyward" "$BIN/skyward"

mkdir -p "$HOME/.config/skyward"
if [ ! -e "$HOME/.config/skyward/config" ]; then
    cat > "$HOME/.config/skyward/config" <<'EOF'
# skyward credentials — chmod 600 this file
# username=
# password=
# security_code=
EOF
    chmod 600 "$HOME/.config/skyward/config"
    echo "wrote template $HOME/.config/skyward/config"
fi

echo "installed: $BIN/skyward  ->  $HERE/target/release/skyward"
"$BIN/skyward" --help >/dev/null && echo "ok"
