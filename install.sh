#!/bin/sh
# domlite installer: binary + headless Chromium, in one line.
#
#   curl -fsSL https://raw.githubusercontent.com/leopoldcst/domlite/main/install.sh | sh
#
# 1. Installs the domlite binary in ~/.local/bin (prebuilt release, or built with cargo if none fits).
# 2. Downloads chrome-headless-shell (Chrome for Testing) in ~/.cache/domlite, unless a Chromium is
#    already available.
#
# Environment variables:
#   DOMLITE_INSTALL_DIR=/path   where to put the binary (default ~/.local/bin)
#   DOMLITE_SKIP_CHROMIUM=1     never download Chromium
#   DOMLITE_BASE_URL=url        where release archives are (default: latest GitHub release)
#   DOMLITE_REPO=url            git repository for the cargo fallback

set -eu

REPO_URL="${DOMLITE_REPO:-https://github.com/leopoldcst/domlite}"
BASE_URL="${DOMLITE_BASE_URL:-https://github.com/leopoldcst/domlite/releases/latest/download}"
BIN_DIR="${DOMLITE_INSTALL_DIR:-$HOME/.local/bin}"
CACHE_DIR="$HOME/.cache/domlite"
CFT="https://googlechromelabs.github.io/chrome-for-testing"
CFT_DL="https://storage.googleapis.com/chrome-for-testing-public"

say() { printf '\033[1m%s\033[0m\n' "$*"; }
warn() { printf '\033[33m! %s\033[0m\n' "$*" >&2; }
die() { printf '\033[31m✗ %s\033[0m\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

has curl || die "curl is required"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

# --- platform -------------------------------------------------------------------------------
os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Linux/x86_64)              target=x86_64-unknown-linux-gnu;  cft=linux64 ;;
  Linux/aarch64|Linux/arm64) target=aarch64-unknown-linux-gnu; cft="" ;;
  Darwin/arm64)              target=aarch64-apple-darwin;      cft=mac-arm64 ;;
  Darwin/x86_64)             target=x86_64-apple-darwin;       cft=mac-x64 ;;
  *) die "unsupported platform: $os $arch (use Docker: see the README)" ;;
esac

# --- 1. binary ------------------------------------------------------------------------------
mkdir -p "$BIN_DIR"
say "→ domlite ($target)"
# A prebuilt binary is used only if it runs here (e.g. a too-old glibc makes it fail).
if curl -fsSL "$BASE_URL/domlite-$target.tar.gz" -o "$TMP/domlite.tar.gz" 2>/dev/null \
   && tar -xzf "$TMP/domlite.tar.gz" -C "$TMP" && "$TMP/domlite" --version >/dev/null 2>&1; then
  install -m 755 "$TMP/domlite" "$BIN_DIR/domlite"
elif has cargo; then
  say "  no prebuilt binary that runs here: building with cargo (1–2 min)"
  cargo install --quiet --locked --force --git "$REPO_URL" --root "$TMP/cargo" domlite
  install -m 755 "$TMP/cargo/bin/domlite" "$BIN_DIR/domlite"
elif ldd --version 2>&1 | grep -qi musl; then
  die "musl systems (Alpine…) are not supported by the prebuilt binary: install Rust (apk add cargo) and rerun, or use Docker"
else
  die "no prebuilt binary that runs on this system ($target), and cargo is not installed (https://rustup.rs)"
fi
say "  installed: $BIN_DIR/domlite"

# --- 2. Chromium ----------------------------------------------------------------------------
find_chrome() {
  [ -n "${DOMLITE_CHROME:-}" ] && [ -x "$DOMLITE_CHROME" ] && { echo "$DOMLITE_CHROME"; return; }
  for p in "$CACHE_DIR"/chrome-headless-shell-*/chrome-headless-shell-*/chrome-headless-shell \
           "$HOME"/.cache/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-*/chrome-headless-shell \
           "$HOME"/.cache/ms-playwright/chromium-*/chrome-linux*/chrome \
           "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
           "/Applications/Chromium.app/Contents/MacOS/Chromium"; do
    [ -x "$p" ] && { echo "$p"; return; }
  done
  for n in chromium chromium-browser google-chrome-stable google-chrome; do
    has "$n" && { command -v "$n"; return; }
  done
}

# The libraries chrome-headless-shell needs, per package manager (servers, WSL and containers lack them).
libs_hint() {
  if has apt-get; then
    asound=libasound2t64; apt-cache show libasound2t64 >/dev/null 2>&1 || asound=libasound2
    echo "  sudo apt-get install -y libnss3 libatk1.0-0 libatk-bridge2.0-0 libcups2 libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 libpango-1.0-0 libcairo2 $asound"
  elif has dnf; then
    echo "  sudo dnf install -y nss atk at-spi2-atk cups-libs libxkbcommon libXcomposite libXdamage libXrandr mesa-libgbm pango cairo alsa-lib"
  elif has pacman; then
    echo "  sudo pacman -S --needed nss atk at-spi2-core libcups libxkbcommon libxcomposite libxdamage libxrandr mesa pango cairo alsa-lib"
  elif has zypper; then
    echo "  sudo zypper install mozilla-nss libatk-1_0-0 libatk-bridge-2_0-0 libcups2 libxkbcommon0 libXcomposite1 libXdamage1 libXrandr2 libgbm1 libpango-1_0-0 libcairo2 libasound2"
  else
    echo "  install your distribution's chromium package, which pulls them in"
  fi
}

chrome=$(find_chrome || true)
if [ -n "$chrome" ]; then
  say "→ Chromium already there: $chrome"
elif [ "${DOMLITE_SKIP_CHROMIUM:-}" = 1 ]; then
  warn "no Chromium found; set DOMLITE_CHROME=/path/to/chrome before using domlite"
elif [ -z "$cft" ]; then
  warn "no Chromium found and none is published for Linux arm64: install one (apt install chromium)"
else
  version=$(curl -fsSL "$CFT/LATEST_RELEASE_STABLE")
  say "→ chrome-headless-shell $version (~130 MB)"
  curl -fSL --progress-bar "$CFT_DL/$version/$cft/chrome-headless-shell-$cft.zip" -o "$TMP/chs.zip"
  dest="$CACHE_DIR/chrome-headless-shell-$version"
  rm -rf "$dest" && mkdir -p "$dest"
  # domlite extracts it itself (keeps the executable bits); unzip & co. are only a fallback.
  if "$BIN_DIR/domlite" unzip "$TMP/chs.zip" "$dest" 2>/dev/null; then :
  elif has unzip; then unzip -q "$TMP/chs.zip" -d "$dest"
  elif has bsdtar; then bsdtar -xf "$TMP/chs.zip" -C "$dest"
  elif has python3; then python3 -m zipfile -e "$TMP/chs.zip" "$dest"
  else die "unzip is required to extract Chromium"
  fi
  chrome="$dest/chrome-headless-shell-$cft/chrome-headless-shell"
  chmod +x "$chrome" 2>/dev/null || true
  # python's zipfile drops the executable bits: restore them on the helper binaries too.
  find "$dest" -type f \( -name 'chrome*' -o -name '*.so*' \) -exec chmod +x {} + 2>/dev/null || true
  say "  installed: $chrome"
  if [ "$os" = Linux ] && has ldd; then
    missing=$(ldd "$chrome" 2>/dev/null | awk '/not found/ {print $1}' | tr '\n' ' ')
    if [ -n "$missing" ]; then
      warn "Chromium needs system libraries that are missing: $missing"
      libs_hint
    fi
  fi
fi

# --- done -----------------------------------------------------------------------------------
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) warn "$BIN_DIR is not in your PATH (the full path below works anyway)" ;;
esac
# Full path: desktop MCP clients (Claude Desktop, Cursor…) don't see the shell's PATH.
cmd="$BIN_DIR/domlite"
echo
say "✓ $("$cmd" --version) is ready. Add it to your agent:"
echo "  claude mcp add domlite -- $cmd mcp"
echo "  other MCP clients: {\"command\": \"$cmd\", \"args\": [\"mcp\"]}"
