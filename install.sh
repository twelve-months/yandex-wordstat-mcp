#!/bin/sh
# Copyright (c) 2026 twelve-months
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
set -eu

REPO="${WORDSTAT_REPO:-twelve-months/yandex-wordstat-mcp}"
RAW_VERSION="${WORDSTAT_VERSION:-}"
MODIFY_PATH="${WORDSTAT_MODIFY_PATH:-1}"

if [ -n "${WORDSTAT_INSTALL_DIR:-}" ]; then
  INSTALL_DIR="$WORDSTAT_INSTALL_DIR"
elif [ -n "${HOME:-}" ]; then
  INSTALL_DIR="${HOME}/.local/bin"
else
  printf 'Error: HOME is unset and WORDSTAT_INSTALL_DIR was not provided.\n' >&2
  exit 1
fi

if command -v curl >/dev/null 2>&1; then
  HTTP_CLIENT="curl"
elif command -v wget >/dev/null 2>&1; then
  HTTP_CLIENT="wget"
else
  printf 'Error: either curl or wget is required to install wordstat.\n' >&2
  exit 1
fi

http_download() {
  if [ "$HTTP_CLIENT" = "curl" ]; then
    curl -fsSL "$1" -o "$2"
  else
    wget -qO "$2" "$1"
  fi
}

resolve_latest_tag() {
  url="https://github.com/${REPO}/releases/latest"
  final_url=""
  resolved=""

  if [ "$HTTP_CLIENT" = "curl" ]; then
    final_url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$url" 2>/dev/null || true)"
  else
    final_url="$(wget -qS --spider --max-redirect=5 "$url" 2>&1 | awk '{if (tolower($0) ~ /^[[:space:]]*location:/) u=$2} END{gsub(/\r/,"",u); print u}' || true)"
  fi

  case "$final_url" in
    */*) resolved="${final_url##*/}" ;;
    *) resolved="" ;;
  esac

  case "$resolved" in
    v[0-9]*)
      printf '%s\n' "$resolved"
      return 0
      ;;
  esac

  api_url="https://api.github.com/repos/${REPO}/releases/latest"
  if [ "$HTTP_CLIENT" = "curl" ]; then
    api_json="$(curl -fsSL -H 'Accept: application/vnd.github+json' "$api_url" 2>/dev/null || true)"
  else
    api_json="$(wget -qO- --header='Accept: application/vnd.github+json' "$api_url" 2>/dev/null || true)"
  fi

  resolved="$(printf '%s\n' "$api_json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  case "$resolved" in
    v[0-9]*)
      printf '%s\n' "$resolved"
      return 0
      ;;
  esac

  printf 'Error: could not resolve latest release tag for %s (got %s).\n' "$REPO" "${resolved:-empty}" >&2
  exit 1
}

if [ -n "$RAW_VERSION" ]; then
  case "$RAW_VERSION" in
    v*) TAG="$RAW_VERSION" ;;
    *) TAG="v${RAW_VERSION}" ;;
  esac
  case "$TAG" in
    v[0-9]*) ;;
    *)
      printf 'Error: invalid WORDSTAT_VERSION=%s (expected e.g. 0.1.0 or v0.1.0).\n' "$RAW_VERSION" >&2
      exit 1
      ;;
  esac
else
  TAG="$(resolve_latest_tag)"
fi

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin)
    case "$ARCH" in
      arm64|aarch64) TARGET="aarch64-apple-darwin" ;;
      x86_64|amd64)
        if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = "1" ]; then
          TARGET="aarch64-apple-darwin"
        else
          TARGET="x86_64-apple-darwin"
        fi
        ;;
      *)
        printf 'Error: unsupported macOS architecture %s. Build from source with: cargo install --git https://github.com/%s.git --locked\n' "$ARCH" "$REPO" >&2
        exit 1
        ;;
    esac
    ;;
  Linux)
    case "$ARCH" in
      x86_64|amd64) TARGET="x86_64-unknown-linux-musl" ;;
      aarch64|arm64) TARGET="aarch64-unknown-linux-musl" ;;
      *)
        printf 'Error: unsupported Linux architecture %s. Build from source with: cargo install --git https://github.com/%s.git --locked\n' "$ARCH" "$REPO" >&2
        exit 1
        ;;
    esac
    ;;
  MINGW*|MSYS*|CYGWIN*)
    printf 'Error: native Windows detected (%s). Run in PowerShell instead:\n  irm https://raw.githubusercontent.com/%s/main/install.ps1 | iex\n' "$OS" "$REPO" >&2
    exit 1
    ;;
  *)
    printf 'Error: unsupported OS %s. Build from source with:\n  cargo install --git https://github.com/%s.git --locked\n' "$OS" "$REPO" >&2
    exit 1
    ;;
esac

TMP_DIR=""
TMP_BIN=""
cleanup() {
  if [ -n "${TMP_BIN:-}" ] && [ -f "$TMP_BIN" ]; then
    rm -f "$TMP_BIN"
  fi
  if [ -n "${TMP_DIR:-}" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}
trap cleanup EXIT INT TERM

TMP_DIR="$(mktemp -d)"
ASSET="wordstat-${TAG}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"

printf 'Downloading %s (%s)...\n' "$ASSET" "$TAG"
http_download "${BASE_URL}/${ASSET}" "${TMP_DIR}/${ASSET}"
http_download "${BASE_URL}/SHA256SUMS.txt" "${TMP_DIR}/SHA256SUMS.txt"

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_SHA="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL_SHA="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{print $1}')"
elif command -v openssl >/dev/null 2>&1; then
  ACTUAL_SHA="$(openssl dgst -sha256 "${TMP_DIR}/${ASSET}" | awk '{print $NF}')"
else
  printf 'Error: sha256sum, shasum, or openssl is required for SHA-256 verification.\n' >&2
  exit 1
fi
ACTUAL_SHA="$(printf '%s' "$ACTUAL_SHA" | tr 'A-F' 'a-f')"

EXPECTED_SHA="$(awk -v f="$ASSET" '{gsub(/\r/, ""); if ($2 == f || $2 == "*" f) {print $1; exit}}' "${TMP_DIR}/SHA256SUMS.txt" | tr 'A-F' 'a-f')"
if [ -z "$EXPECTED_SHA" ]; then
  printf 'Error: checksum entry for %s not found in SHA256SUMS.txt.\n' "$ASSET" >&2
  exit 1
fi
if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
  printf 'Error: SHA-256 mismatch for %s (expected %s, got %s).\n' "$ASSET" "$EXPECTED_SHA" "$ACTUAL_SHA" >&2
  exit 1
fi

tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
if [ ! -f "${TMP_DIR}/wordstat" ]; then
  printf 'Error: extracted archive did not contain wordstat binary.\n' >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
TMP_BIN="${INSTALL_DIR}/.wordstat.tmp.$$"
cp "${TMP_DIR}/wordstat" "$TMP_BIN"
chmod 755 "$TMP_BIN"
mv -f "$TMP_BIN" "${INSTALL_DIR}/wordstat"
TMP_BIN=""

append_path_line() {
  rc_file="$1"
  mode="$2"
  mkdir -p "$(dirname "$rc_file")"
  if [ -f "$rc_file" ]; then
    if grep -Fq "$INSTALL_DIR" "$rc_file"; then
      return 0
    fi
    if [ -n "${HOME:-}" ] && [ "$INSTALL_DIR" = "${HOME}/.local/bin" ] && grep -Fq '.local/bin' "$rc_file"; then
      return 0
    fi
  fi
  if [ "$mode" = "fish" ]; then
    printf '\n# yandex-wordstat-mcp (wordstat)\nfish_add_path "%s"\n' "$INSTALL_DIR" >> "$rc_file"
  else
    printf "\n# yandex-wordstat-mcp (wordstat)\nexport PATH=\"%s:\$PATH\"\n" "$INSTALL_DIR" >> "$rc_file"
  fi
  printf 'Updated %s with %s\n' "$rc_file" "$INSTALL_DIR"
}

in_path=0
case ":${PATH:-}:" in
  *":${INSTALL_DIR}:"*) in_path=1 ;;
esac

if [ "$in_path" -eq 0 ] && [ "$MODIFY_PATH" != "0" ] && [ -n "${HOME:-}" ]; then
  case "${SHELL:-}" in
    */zsh)
      append_path_line "${HOME}/.zshrc" "posix"
      ;;
    */bash)
      append_path_line "${HOME}/.bashrc" "posix"
      if [ -f "${HOME}/.bash_profile" ]; then
        append_path_line "${HOME}/.bash_profile" "posix"
      fi
      ;;
    */fish)
      append_path_line "${HOME}/.config/fish/config.fish" "fish"
      ;;
    *)
      append_path_line "${HOME}/.profile" "posix"
      ;;
  esac
fi

printf 'Installed wordstat to %s/wordstat\n' "$INSTALL_DIR"
"${INSTALL_DIR}/wordstat" --version
if [ "$in_path" -eq 0 ]; then
  printf "Run in this shell to use wordstat immediately:\n  export PATH=\"%s:\$PATH\"\n" "$INSTALL_DIR"
fi
