#!/usr/bin/env bash
# Build the release binary and install it to ~/.local/bin/figma-mcp-rust
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/figma-mcp-rust "$HOME/.local/bin/figma-mcp-rust"
echo "Installed: $HOME/.local/bin/figma-mcp-rust"
