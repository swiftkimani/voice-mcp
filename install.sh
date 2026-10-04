#!/usr/bin/env sh
# voice-mcp installer. Safe to re-run.
#   curl -fsSL https://raw.githubusercontent.com/swiftkimani/voice-mcp/main/install.sh | sh
# Downloads a prebuilt binary when one exists for this machine, otherwise builds
# from source with cargo. Then fetches the speech model and prints the MCP config.
set -eu

REPO="swiftkimani/voice-mcp"
BIN_DIR="${VOICE_MCP_BIN_DIR:-$HOME/.voice-mcp/bin}"
MODEL="${VOICE_MCP_MODEL:-}"

os="$(uname -s)"; arch="$(uname -m)"
case "$os" in
  Darwin) target_os="macos" ;;
  Linux)  target_os="linux" ;;
  MINGW*|MSYS*|CYGWIN*) target_os="windows" ;;
  *) echo "Unsupported OS: $os"; exit 1 ;;
esac
case "$arch" in
  arm64|aarch64) target_arch="aarch64" ;;
  x86_64|amd64)  target_arch="x86_64" ;;
  *) echo "Unsupported CPU: $arch"; exit 1 ;;
esac
asset="voice-mcp-${target_os}-${target_arch}.tar.gz"
mkdir -p "$BIN_DIR"

download_release() {
  url="https://github.com/${REPO}/releases/latest/download/${asset}"
  echo "→ Trying prebuilt binary: $url"
  tmp="$(mktemp -d)"
  if curl -fsSL --retry 5 --retry-delay 3 -o "$tmp/$asset" "$url"; then
    tar -xzf "$tmp/$asset" -C "$tmp"
    mv "$tmp/voice-mcp" "$BIN_DIR/voice-mcp"
    chmod +x "$BIN_DIR/voice-mcp"
    rm -rf "$tmp"
    return 0
  fi
  rm -rf "$tmp"
  return 1
}

build_from_source() {
  echo "→ No prebuilt binary for ${target_os}-${target_arch}; building from source (needs Rust + cmake)"
  command -v cargo >/dev/null || { echo "Install Rust first: https://rustup.rs"; exit 1; }
  command -v cmake >/dev/null || { echo "Install cmake first (brew install cmake / apt install cmake)"; exit 1; }
  cargo install --git "https://github.com/${REPO}" --root "$HOME/.voice-mcp" --locked
}

download_release || build_from_source

echo "→ Installed $BIN_DIR/voice-mcp"
if [ -n "$MODEL" ]; then
  "$BIN_DIR/voice-mcp" setup --model "$MODEL"
else
  "$BIN_DIR/voice-mcp" setup
fi

echo
echo "Add to your shell PATH (optional):  export PATH=\"$BIN_DIR:\$PATH\""
echo "Claude Code:  claude mcp add voice -- $BIN_DIR/voice-mcp serve"
echo "Other clients: paste the JSON printed above into their MCP settings."
echo "Check:        $BIN_DIR/voice-mcp doctor"
