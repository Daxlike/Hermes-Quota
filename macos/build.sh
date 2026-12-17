#!/bin/bash
# Compile Hermes Quota Bar et assemble l'application (macOS 13 ou plus).
#
#   ./build.sh            compile pour ce Mac       -> build/HermesQuotaBar.app
#   ./build.sh --install  compile, installe dans Applications et lance
#   ./build.sh --zip      compile pour puce Apple ET Intel, puis crée
#                         dist/HermesQuotaBar-<version>-mac.zip à envoyer à un ami
#
# Prérequis : les outils de développement Apple (une seule fois) :
#   xcode-select --install
set -euo pipefail
cd "$(dirname "$0")"

VERSION="1.0.4"
NAME="HermesQuotaBar"
APP="build/$NAME.app"
BUNDLE_ID="fr.relbisa.HermesQuotaBar"
MODE="${1:-}"

case "$MODE" in
  ""|--install|--zip) ;;
  *) echo "Option inconnue : $MODE (attendu : rien, --install ou --zip)"; exit 2 ;;
esac

if ! command -v swift >/dev/null 2>&1; then
  echo "Swift est introuvable. Installez les outils de développement Apple :"
  echo "  xcode-select --install"
  exit 1
fi

if [ "$MODE" = "--zip" ]; then
  ARCHS="arm64 x86_64"
else
  ARCHS="$(uname -m)"
fi

echo "==> Compilation $VERSION ($ARCHS)"
BINARIES=()
for ARCH in $ARCHS; do
  TRIPLE="$ARCH-apple-macosx13.0"
  swift build -c release --triple "$TRIPLE" --product "$NAME"
  BIN_DIR="$(swift build -c release --triple "$TRIPLE" --product "$NAME" --show-bin-path)"
  BINARIES+=("$BIN_DIR/$NAME")
done

echo "==> Assemblage de $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [ "${#BINARIES[@]}" -gt 1 ]; then
  lipo -create "${BINARIES[@]}" -output "$APP/Contents/MacOS/$NAME"
else
  cp "${BINARIES[0]}" "$APP/Contents/MacOS/$NAME"
fi
sed "s/__VERSION__/$VERSION/g" Resources/Info.plist > "$APP/Contents/Info.plist"
cp Resources/AppIcon.icns Resources/hermes-light.png Resources/hermes-dark.png "$APP/Contents/Resources/"

# Signature ad hoc : obligatoire sur puce Apple, sans compte développeur.
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP"
echo "==> OK : $APP ($(du -sh "$APP" | cut -f1))"
lipo -archs "$APP/Contents/MacOS/$NAME" | sed 's/^/    architectures : /'

if [ "$MODE" = "--install" ]; then
  if [ -w /Applications ]; then DEST="/Applications"; else DEST="$HOME/Applications"; mkdir -p "$DEST"; fi
  echo "==> Installation dans $DEST"
  osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
  sleep 1
  pkill -x "$NAME" >/dev/null 2>&1 || true
  rm -rf "$DEST/$NAME.app"
  cp -R "$APP" "$DEST/"
  open "$DEST/$NAME.app"
  echo "==> Lancée. La pilule apparaît dans la barre des menus."
fi

if [ "$MODE" = "--zip" ]; then
  mkdir -p dist
  ZIP="dist/$NAME-$VERSION-mac.zip"
  rm -f "$ZIP"
  ditto -c -k --keepParent "$APP" "$ZIP"
  echo "==> Archive à partager : $ZIP ($(du -h "$ZIP" | cut -f1))"
fi
