#!/usr/bin/env bash
# Publishes Hawk Linux bundles (AppImage + .deb) into an existing GitHub release v<versao>
# on Persith/hawk-releases, preserving all Windows keys inside latest.json.
# Usage:
#   bash scripts/publicar-linux.sh [--versao 2.1.12] [--sem-build] [--simular] [--latest-base caminho.json]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

VERSAO="$(node -p "require('./package.json').version")"
SEM_BUILD=0
SIMULAR=0
LATEST_BASE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --versao) VERSAO="$2"; shift 2 ;;
    --sem-build) SEM_BUILD=1; shift ;;
    --simular) SIMULAR=1; shift ;;
    --latest-base) LATEST_BASE="$2"; shift 2 ;;
    *) echo "Opção desconhecida: $1" >&2; exit 1 ;;
  esac
done

if [[ ! "$VERSAO" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Versão inválida: $VERSAO (use X.Y.Z)" >&2
  exit 1
fi

KEY_PATH="${HOME}/.hawk-chaves/hawk-updater.key"
if [[ "$SIMULAR" -eq 0 && ! -f "$KEY_PATH" ]]; then
  echo "Falta a chave de assinatura em $KEY_PATH (não publique sem assinatura)." >&2
  exit 1
fi

if [[ "$SEM_BUILD" -eq 0 && "$SIMULAR" -eq 0 ]]; then
  node scripts/build.js
fi

CACHE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}"
BUNDLE_DIR="$CACHE_HOME/hawk-build/release/bundle"

find_bundle() {
  local sub="$1"
  local ext="$2"
  find "$BUNDLE_DIR/$sub" -maxdepth 1 -type f -name "*${VERSAO}*${ext}" 2>/dev/null | head -n 1 || true
}

APPIMAGE_SRC="$(find_bundle appimage .AppImage)"
DEB_SRC="$(find_bundle deb .deb)"

APPIMAGE_URL="https://github.com/Persith/hawk-releases/releases/download/v${VERSAO}/Hawk_${VERSAO}_amd64.AppImage"
DEB_URL="https://github.com/Persith/hawk-releases/releases/download/v${VERSAO}/Hawk_${VERSAO}_amd64.deb"

TMP_OUT="$(mktemp -d)"
trap 'rm -rf "$TMP_OUT"' EXIT

if [[ "$SIMULAR" -eq 1 ]]; then
  echo "=== [SIMULAÇÃO] publicar-linux.sh (nada será enviado ao GitHub) ==="
  echo "Release alvo: v${VERSAO} em Persith/hawk-releases"

  BASE_JSON="$TMP_OUT/base-latest.json"
  if [[ -n "$LATEST_BASE" && -f "$LATEST_BASE" ]]; then
    cp "$LATEST_BASE" "$BASE_JSON"
  else
    cat > "$BASE_JSON" <<EOF
{
  "version": "${VERSAO}",
  "notes": "Exemplo de release Windows (simulação local)",
  "pub_date": "$(date -u +"%Y-%m-%dT%H:%M:%SZ")",
  "platforms": {
    "windows-x86_64": {
      "signature": "<WINDOWS_SIGNATURE>",
      "url": "https://github.com/Persith/hawk-releases/releases/download/v${VERSAO}/Hawk_${VERSAO}_x64-setup.exe"
    },
    "windows-x86_64-nsis": {
      "signature": "<WINDOWS_SIGNATURE>",
      "url": "https://github.com/Persith/hawk-releases/releases/download/v${VERSAO}/Hawk_${VERSAO}_x64-setup.exe"
    }
  }
}
EOF
  fi

  APP_SIG_VAL="<ASSINATURA_APPIMAGE_PENDENTE>"
  DEB_SIG_VAL="<ASSINATURA_DEB_PENDENTE>"
  if [[ -n "$APPIMAGE_SRC" && -f "${APPIMAGE_SRC}.sig" ]]; then
    APP_SIG_VAL="$(cat "${APPIMAGE_SRC}.sig")"
  fi
  if [[ -n "$DEB_SRC" && -f "${DEB_SRC}.sig" ]]; then
    DEB_SIG_VAL="$(cat "${DEB_SRC}.sig")"
  fi

  node scripts/merge-latest.js \
    --base "$BASE_JSON" \
    --out "$TMP_OUT/latest.json" \
    --appimage-url "$APPIMAGE_URL" \
    --appimage-sig "$APP_SIG_VAL" \
    --deb-url "$DEB_URL" \
    --deb-sig "$DEB_SIG_VAL"

  echo "Artefatos encontrados:"
  echo "  AppImage: ${APPIMAGE_SRC:-"(não gerado ainda)"}"
  echo "  AppImage .sig: $( [[ -n "$APPIMAGE_SRC" && -f "${APPIMAGE_SRC}.sig" ]] && echo "${APPIMAGE_SRC}.sig" || echo "(não encontrado)" )"
  echo "  .deb:     ${DEB_SRC:-"(não gerado ainda)"}"
  echo "  .deb .sig: $( [[ -n "$DEB_SRC" && -f "${DEB_SRC}.sig" ]] && echo "${DEB_SRC}.sig" || echo "(não encontrado)" )"
  echo "Comando gh que seria executado:"
  echo "  gh release download v${VERSAO} --repo Persith/hawk-releases -p latest.json -D <tmp>"
  echo "  gh release upload v${VERSAO} --repo Persith/hawk-releases --clobber \\"
  echo "    Hawk_${VERSAO}_amd64.AppImage Hawk_${VERSAO}_amd64.AppImage.sig \\"
  echo "    Hawk_${VERSAO}_amd64.deb Hawk_${VERSAO}_amd64.deb.sig \\"
  echo "    Hawk-Linux.AppImage Hawk-Linux.deb latest.json"
  echo "=== latest.json final (simulado) ==="
  cat "$TMP_OUT/latest.json"
  exit 0
fi

if [[ -z "$APPIMAGE_SRC" || ! -f "${APPIMAGE_SRC}.sig" ]]; then
  echo "Não achei .AppImage assinado em $BUNDLE_DIR/appimage" >&2
  exit 1
fi
if [[ -z "$DEB_SRC" || ! -f "${DEB_SRC}.sig" ]]; then
  echo "Não achei .deb assinado em $BUNDLE_DIR/deb" >&2
  exit 1
fi

APPIMAGE_NAMED="$TMP_OUT/Hawk_${VERSAO}_amd64.AppImage"
APPIMAGE_SIG="$TMP_OUT/Hawk_${VERSAO}_amd64.AppImage.sig"
DEB_NAMED="$TMP_OUT/Hawk_${VERSAO}_amd64.deb"
DEB_SIG="$TMP_OUT/Hawk_${VERSAO}_amd64.deb.sig"

cp "$APPIMAGE_SRC" "$APPIMAGE_NAMED"
cp "${APPIMAGE_SRC}.sig" "$APPIMAGE_SIG"
cp "$DEB_SRC" "$DEB_NAMED"
cp "${DEB_SRC}.sig" "$DEB_SIG"
cp "$APPIMAGE_SRC" "$TMP_OUT/Hawk-Linux.AppImage"
cp "$DEB_SRC" "$TMP_OUT/Hawk-Linux.deb"

BASE_JSON="$TMP_OUT/base-latest.json"
gh release download "v${VERSAO}" --repo Persith/hawk-releases -p latest.json -O "$BASE_JSON"

node scripts/merge-latest.js \
  --base "$BASE_JSON" \
  --out "$TMP_OUT/latest.json" \
  --appimage-url "$APPIMAGE_URL" \
  --appimage-sig "$(cat "$APPIMAGE_SIG")" \
  --deb-url "$DEB_URL" \
  --deb-sig "$(cat "$DEB_SIG")"

gh release upload "v${VERSAO}" --repo Persith/hawk-releases --clobber \
  "$APPIMAGE_NAMED" "$APPIMAGE_SIG" \
  "$DEB_NAMED" "$DEB_SIG" \
  "$TMP_OUT/Hawk-Linux.AppImage" "$TMP_OUT/Hawk-Linux.deb" \
  "$TMP_OUT/latest.json"

echo "Publicado Linux para Hawk v${VERSAO} em Persith/hawk-releases."
