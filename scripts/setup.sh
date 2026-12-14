#!/usr/bin/env bash
set -euo pipefail
CALLER_PATH=$PATH

# Reproducible Ubuntu x86_64 toolchain for the wasm-tuts examples.
# Rust is pinned to the stable 1.97.1 release because the tutorials record
# version-sensitive generated code and output for that compiler line.

PINNED_RUST_TOOLCHAIN=1.97.1
RUST_TOOLCHAIN="${RUST_TOOLCHAIN:-$PINNED_RUST_TOOLCHAIN}"
NODE_VERSION="${NODE_VERSION:-26.15.0}"
WASM_BINDGEN_VERSION="${WASM_BINDGEN_VERSION:-0.2.130}"
WASM_TOOLS_VERSION="${WASM_TOOLS_VERSION:-1.264.0}"
WIT_BINDGEN_VERSION="${WIT_BINDGEN_VERSION:-0.64.1}"
WASMTIME_VERSION="${WASMTIME_VERSION:-51.0.1}"
WAC_VERSION="${WAC_VERSION:-0.12.1}"
BINARYEN_VERSION="${BINARYEN_VERSION:-134.a}"
JCO_VERSION="${JCO_VERSION:-1.43.0}"
TYPST_VERSION="${TYPST_VERSION:-0.15.1}"

if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  echo "setup.sh currently supports Ubuntu Linux x86_64" >&2
  exit 1
fi

if [[ ${EUID:-$(id -u)} -eq 0 ]]; then
  SUDO=()
elif command -v sudo >/dev/null 2>&1; then
  SUDO=(sudo)
else
  echo "root privileges or sudo are required for system packages and /opt installs" >&2
  exit 1
fi

export DEBIAN_FRONTEND=noninteractive
"${SUDO[@]}" apt-get update
"${SUDO[@]}" apt-get install -y --no-install-recommends \
  ca-certificates curl xz-utils tar gzip git build-essential pkg-config file python3 zip

if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
    sh -s -- -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN"
fi
# shellcheck source=/dev/null
source "$HOME/.cargo/env" 2>/dev/null || export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal
rustup default "$RUST_TOOLCHAIN"
rustup target add --toolchain "$RUST_TOOLCHAIN" wasm32-unknown-unknown wasm32-wasip2
# rust-toolchain.toml intentionally pins repository commands to the validated
# compiler even when setup is asked to install a different default toolchain.
if [[ "$RUST_TOOLCHAIN" != "$PINNED_RUST_TOOLCHAIN" ]]; then
  rustup toolchain install "$PINNED_RUST_TOOLCHAIN" --profile minimal
  rustup target add --toolchain "$PINNED_RUST_TOOLCHAIN" wasm32-unknown-unknown wasm32-wasip2
fi

fetch() {
  curl -fL --retry 3 --retry-delay 2 -o "$1" "$2"
}

install_tar() {
  local url=$1 format=$2 dest=$3
  if [[ -f "$dest/.source" ]] && [[ "$(cat "$dest/.source")" == "$url" ]]; then
    return
  fi
  local tmp
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' RETURN
  fetch "$tmp/archive" "$url"
  mkdir -p "$tmp/tree"
  case "$format" in
    tar.gz) tar -xzf "$tmp/archive" -C "$tmp/tree" ;;
    tar.xz) tar -xJf "$tmp/archive" -C "$tmp/tree" ;;
    *) echo "unknown archive format $format" >&2; exit 1 ;;
  esac
  "${SUDO[@]}" rm -rf "$dest"
  "${SUDO[@]}" mkdir -p "$dest"
  local root
  root=$(find "$tmp/tree" -mindepth 1 -maxdepth 1 -type d | head -1)
  if [[ -n "$root" ]]; then
    "${SUDO[@]}" cp -a "$root"/. "$dest"/
  else
    "${SUDO[@]}" cp -a "$tmp/tree"/. "$dest"/
  fi
  printf '%s' "$url" | "${SUDO[@]}" tee "$dest/.source" >/dev/null
  rm -rf "$tmp"
  trap - RETURN
}

OPT=/opt/wasm-tuts
"${SUDO[@]}" mkdir -p "$OPT"

install_tar \
  "https://github.com/bytecodealliance/wasmtime/releases/download/v${WASMTIME_VERSION}/wasmtime-v${WASMTIME_VERSION}-x86_64-linux.tar.xz" \
  tar.xz "$OPT/wasmtime"
install_tar \
  "https://github.com/bytecodealliance/wasm-tools/releases/download/v${WASM_TOOLS_VERSION}/wasm-tools-${WASM_TOOLS_VERSION}-x86_64-linux.tar.gz" \
  tar.gz "$OPT/wasm-tools"
install_tar \
  "https://github.com/bytecodealliance/wit-bindgen/releases/download/v${WIT_BINDGEN_VERSION}/wit-bindgen-${WIT_BINDGEN_VERSION}-x86_64-linux.tar.gz" \
  tar.gz "$OPT/wit-bindgen"
install_tar \
  "https://github.com/rustwasm/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-x86_64-unknown-linux-musl.tar.gz" \
  tar.gz "$OPT/wasm-bindgen"
install_tar \
  "https://github.com/WebAssembly/binaryen/releases/download/version_${BINARYEN_VERSION}/binaryen-version_${BINARYEN_VERSION}-x86_64-linux.tar.gz" \
  tar.gz "$OPT/binaryen"
install_tar \
  "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/typst-x86_64-unknown-linux-musl.tar.xz" \
  tar.xz "$OPT/typst"

WAC_URL="https://github.com/bytecodealliance/wac/releases/download/v${WAC_VERSION}/wac-cli-x86_64-unknown-linux-musl"
if [[ ! -f "$OPT/.wac-source" ]] || [[ "$(cat "$OPT/.wac-source" 2>/dev/null || true)" != "$WAC_URL" ]]; then
  fetch /tmp/wac-cli "$WAC_URL"
  "${SUDO[@]}" install -m 0755 /tmp/wac-cli "$OPT/wac"
  printf '%s' "$WAC_URL" | "${SUDO[@]}" tee "$OPT/.wac-source" >/dev/null
  rm -f /tmp/wac-cli
fi

NODE_OPT="$OPT/node-v${NODE_VERSION}"
if [[ ! -x "$NODE_OPT/bin/node" ]]; then
  tmp=$(mktemp -d)
  fetch "$tmp/node.tar.xz" "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz"
  "${SUDO[@]}" rm -rf "$NODE_OPT"
  "${SUDO[@]}" mkdir -p "$NODE_OPT"
  "${SUDO[@]}" tar -xJf "$tmp/node.tar.xz" -C "$NODE_OPT" --strip-components=1
  rm -rf "$tmp"
fi

# Put these first for commands run inside this script. On a clean Ubuntu machine
# /usr/local/bin is already ahead of /usr/bin for subsequent shells.
export PATH="$NODE_OPT/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
for tool in wasmtime wasm-tools wit-bindgen wasm-bindgen wac; do
  "${SUDO[@]}" ln -sf "$OPT/$tool/$tool" "/usr/local/bin/$tool" 2>/dev/null || true
done
# wac and several archives install their executable at the root of their directory.
[[ -x "$OPT/wac" ]] && "${SUDO[@]}" ln -sf "$OPT/wac" /usr/local/bin/wac
[[ -x "$OPT/binaryen/bin/wasm-opt" ]] && "${SUDO[@]}" ln -sf "$OPT/binaryen/bin/wasm-opt" /usr/local/bin/wasm-opt
[[ -x "$OPT/typst/typst" ]] && "${SUDO[@]}" ln -sf "$OPT/typst/typst" /usr/local/bin/typst
"${SUDO[@]}" ln -sf "$NODE_OPT/bin/node" /usr/local/bin/node
"${SUDO[@]}" ln -sf "$NODE_OPT/bin/npm" /usr/local/bin/npm
"${SUDO[@]}" ln -sf "$NODE_OPT/bin/npx" /usr/local/bin/npx

"${SUDO[@]}" env PATH="$PATH" npm install -g "@bytecodealliance/jco@${JCO_VERSION}"
if [[ -x "$NODE_OPT/bin/jco" ]]; then
  "${SUDO[@]}" ln -sf "$NODE_OPT/bin/jco" /usr/local/bin/jco
fi

resolved_node=$(PATH="$CALLER_PATH:/usr/local/bin" command -v node || true)
if [[ "$resolved_node" != /usr/local/bin/node ]] && [[ "$resolved_node" != "$NODE_OPT/bin/node" ]]; then
  echo "warning: 'node' on PATH is $resolved_node ($("$resolved_node" --version 2>/dev/null || echo unknown)), not the pinned v${NODE_VERSION}." >&2
  echo "warning: put /usr/local/bin first on PATH, or lesson 08's jco async check will fail (Node < 26 has no JSPI)." >&2
fi

printf '\nInstalled versions:\n'
printf 'rustup: '; rustup --version | head -1
printf 'rustc: '; rustup run "$RUST_TOOLCHAIN" rustc --version
printf 'cargo: '; rustup run "$RUST_TOOLCHAIN" cargo --version
printf 'rust targets: '; rustup target list --installed --toolchain "$RUST_TOOLCHAIN" | tr '\n' ' '; echo
if [[ "$RUST_TOOLCHAIN" != "$PINNED_RUST_TOOLCHAIN" ]]; then
  printf 'repository rust targets (%s): ' "$PINNED_RUST_TOOLCHAIN"; rustup target list --installed --toolchain "$PINNED_RUST_TOOLCHAIN" | tr '\n' ' '; echo
fi
printf 'node: '; node --version
printf 'npm: '; npm --version
printf 'jco: '; jco --version
printf 'wasm-bindgen: '; wasm-bindgen --version
printf 'wasm-tools: '; wasm-tools --version
printf 'wit-bindgen: '; wit-bindgen --version
printf 'wasmtime: '; wasmtime --version
printf 'wac: '; wac --version
printf 'wasm-opt: '; wasm-opt --version
printf 'typst: '; typst --version
if wasmtime wizer --help >/dev/null 2>&1; then
  echo "wasmtime wizer: present (subcommand of wasmtime ${WASMTIME_VERSION}; no separate version flag)"
else
  echo "wasmtime wizer: missing" >&2
  exit 1
fi
