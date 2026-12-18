#!/bin/sh
set -e
cd "$(dirname "$0")"

TARGET=${TARGET:-x86_64-unknown-linux-musl}
CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release --target "$TARGET"

rm -rf AppDir
mkdir -p AppDir/usr/bin AppDir/usr/share/applications AppDir/usr/share/icons/hicolor/256x256/apps
cp "target/$TARGET/release/newsreader" AppDir/usr/bin/
cp assets/icon.png AppDir/newsreader.png
cp assets/icon.png AppDir/usr/share/icons/hicolor/256x256/apps/newsreader.png
ln -sf newsreader.png AppDir/.DirIcon
cp AppDir/newsreader.desktop AppDir/usr/share/applications/ 2>/dev/null || {
  cat > AppDir/newsreader.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Știri
GenericName=Cititor de știri
Comment=Știri din surse verificate, fără paywall, actualizate la fiecare oră
Exec=newsreader
Icon=newsreader
Terminal=false
Categories=Network;News;Utility;
Keywords=news;stiri;rss;mediafax;dw;
StartupWMClass=newsreader
EOF
  cp AppDir/newsreader.desktop AppDir/usr/share/applications/
}
cat > AppDir/AppRun <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/newsreader" "$@"
EOF
chmod +x AppDir/AppRun AppDir/usr/bin/newsreader

VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
APPIMAGETOOL=${APPIMAGETOOL:-appimagetool}
if command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  "$APPIMAGETOOL" --comp zstd AppDir "Stiri-${VERSION}-x86_64.AppImage"
else
  echo "appimagetool nu este instalat: https://github.com/AppImage/appimagetool" >&2
  exit 1
fi
echo "Gata: Stiri-${VERSION}-x86_64.AppImage"
