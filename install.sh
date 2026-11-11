#!/usr/bin/env bash
# Install system deps (optional OCR libs) and build/install todo-rs.
# Detects OS / CPU / package manager. Does not run with sudo unless the
# platform package manager requires it (apt/dnf/pacman/zypper/apk).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

DEPS_ONLY=0
WITH_OCR=1
SKIP_INSTALL_BIN=0
YES=0

usage() {
  cat <<'EOF'
Usage: ./install.sh [options]

  Professional installer for todo-rs: detects your OS and CPU, installs the
  libraries this repo needs to build, then builds a release binary.

Options:
  --deps-only      Only install system packages (Rust toolchain + OCR libs)
  --no-ocr         Build without image OCR (no Tesseract / Leptonica needed)
  --deps-skip-bin  Install deps and build, but do not `cargo install`
  -y, --yes        Do not ask before using sudo for system packages
  -h, --help       Show this help

Examples:
  ./install.sh                 # deps + release build + cargo install (with OCR)
  ./install.sh --no-ocr        # minimal build (text ingest only)
  ./install.sh --deps-only     # just packages / rustup
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --deps-only) DEPS_ONLY=1 ;;
    --no-ocr) WITH_OCR=0 ;;
    --deps-skip-bin) SKIP_INSTALL_BIN=1 ;;
    -y|--yes) YES=1 ;;
    -h|--help) usage; exit 0 ;;
    *)
      echo "unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

OS="$(uname -s)"
ARCH="$(uname -m)"
echo "Host: OS=${OS} arch=${ARCH}"

have() { command -v "$1" >/dev/null 2>&1; }

run_root() {
  if [[ "$(id -u)" -eq 0 ]]; then
    "$@"
  elif have sudo; then
    if [[ "$YES" -eq 1 ]]; then
      sudo "$@"
    else
      echo "Need administrator privileges for: $*"
      sudo "$@"
    fi
  else
    echo "error: cannot install packages (no sudo / not root): $*" >&2
    exit 1
  fi
}

ensure_rust() {
  if have cargo && have rustc; then
    echo "Rust: $(rustc --version)"
    return 0
  fi
  echo "Rust toolchain not found — installing via rustup"
  if ! have curl; then
    echo "error: curl is required to install rustup" >&2
    exit 1
  fi
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  # shellcheck disable=SC1091
  source "${HOME}/.cargo/env"
  echo "Rust: $(rustc --version)"
}

install_ocr_darwin() {
  if ! have brew; then
    echo "error: Homebrew not found. Install from https://brew.sh then re-run." >&2
    exit 1
  fi
  echo "Installing OCR build deps with Homebrew (tesseract, pkgconf)"
  brew install tesseract pkgconf
}

install_ocr_linux() {
  if have apt-get; then
    echo "Installing OCR build deps with apt"
    run_root apt-get update -y
    run_root apt-get install -y \
      build-essential pkg-config \
      tesseract-ocr libtesseract-dev libleptonica-dev \
      tesseract-ocr-eng
  elif have dnf; then
    echo "Installing OCR build deps with dnf"
    run_root dnf install -y \
      gcc gcc-c++ make pkgconf-pkg-config \
      tesseract tesseract-devel leptonica-devel \
      tesseract-langpack-eng
  elif have pacman; then
    echo "Installing OCR build deps with pacman"
    run_root pacman -Sy --noconfirm \
      base-devel pkgconf tesseract tesseract-data-eng leptonica
  elif have zypper; then
    echo "Installing OCR build deps with zypper"
    run_root zypper install -y \
      gcc gcc-c++ make pkg-config \
      tesseract-ocr tesseract-ocr-devel leptonica-devel
  elif have apk; then
    echo "Installing OCR build deps with apk"
    run_root apk add --no-cache \
      build-base pkgconf tesseract-ocr tesseract-ocr-dev leptonica-dev
  elif have brew; then
    # Linuxbrew
    echo "Installing OCR build deps with Homebrew"
    brew install tesseract pkgconf
  else
    echo "error: no supported package manager (apt, dnf, pacman, zypper, apk, brew)" >&2
    echo "Install Tesseract + Leptonica + pkg-config manually, then rebuild." >&2
    exit 1
  fi
}

install_deps() {
  ensure_rust
  if [[ "$WITH_OCR" -eq 0 ]]; then
    echo "Skipping OCR system libraries (--no-ocr)"
    return 0
  fi
  case "$OS" in
    Darwin)
      install_ocr_darwin
      ;;
    Linux)
      install_ocr_linux
      ;;
    MINGW*|MSYS*|CYGWIN*)
      echo "error: native Windows is not supported by this installer." >&2
      echo "Use WSL2 and re-run ./install.sh from Linux." >&2
      exit 1
      ;;
    *)
      echo "error: unsupported OS '${OS}'" >&2
      exit 1
      ;;
  esac

  if [[ -z "${PKG_CONFIG_PATH:-}" ]]; then
    for candidate in /opt/homebrew/lib/pkgconfig /usr/local/lib/pkgconfig; do
      if [[ -d "$candidate" ]]; then
        export PKG_CONFIG_PATH="$candidate${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
      fi
    done
  fi
  if have pkg-config && pkg-config --exists tesseract; then
    echo "pkg-config tesseract: $(pkg-config --modversion tesseract)"
  else
    echo "warning: pkg-config cannot see tesseract yet; build may still work if libs are on the linker path"
  fi
}

build_and_install() {
  local features=(--features ocr)
  if [[ "$WITH_OCR" -eq 0 ]]; then
    features=(--no-default-features)
  fi

  echo "Building release (${features[*]})"
  cargo build --release "${features[@]}"

  if [[ "$SKIP_INSTALL_BIN" -eq 1 ]]; then
    echo "Binary: ${ROOT}/target/release/todo-rs"
    return 0
  fi

  echo "Installing into cargo bin directory"
  cargo install --path "$ROOT" --force "${features[@]}"
  echo "Installed: $(command -v todo-rs || echo "$HOME/.cargo/bin/todo-rs")"
  todo-rs --version || true
}

install_deps
if [[ "$DEPS_ONLY" -eq 1 ]]; then
  echo "Done (deps only)."
  exit 0
fi
build_and_install
echo "Done."
