#!/bin/sh
set -e
cd "$(dirname "$0")"
export APPIMAGE_EXTRACT_AND_RUN=1

if ! command -v cargo >/dev/null 2>&1; then
  if [ -f "$HOME/.cargo/env" ]; then
    . "$HOME/.cargo/env"
  else
    echo "cargo nu a fost gasit. Ruleaza: . \"\$HOME/.cargo/env\" sau instaleaza Rust de pe https://rustup.rs" >&2
    exit 1
  fi
fi

TARGET=${TARGET:-}
if [ -z "$TARGET" ]; then
  TARGET=x86_64-unknown-linux-gnu
  if command -v musl-gcc >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
    rustup target add x86_64-unknown-linux-musl >/dev/null 2>&1 || true
    SYSROOT=$(rustc --print sysroot 2>/dev/null || true)
    if [ -n "$SYSROOT" ] && [ -d "$SYSROOT/lib/rustlib/x86_64-unknown-linux-musl" ]; then
      TARGET=x86_64-unknown-linux-musl
      export CC_x86_64_unknown_linux_musl=musl-gcc
    else
      echo "Atenție: target-ul musl nu e disponibil, construiesc pe target-ul gnu standard." >&2
    fi
  fi
fi
echo "Build target: $TARGET"
cargo build --release --target "$TARGET"

rm -rf AppDir
mkdir -p AppDir/usr/bin AppDir/usr/share/applications AppDir/usr/share/icons/hicolor/256x256/apps
cp "target/$TARGET/release/newsreader" AppDir/usr/bin/
cp assets/icon.png AppDir/newsreader.png
cp assets/icon.png AppDir/usr/share/icons/hicolor/256x256/apps/newsreader.png
ln -sf newsreader.png AppDir/.DirIcon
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
cat > AppDir/AppRun <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/newsreader" "$@"
EOF
chmod +x AppDir/AppRun AppDir/usr/bin/newsreader

VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
APPIMAGETOOL=${APPIMAGETOOL:-appimagetool}
if ! command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  if [ ! -x bin/appimagetool ]; then
    echo "appimagetool nu e instalat; îl descarc în ./bin ..."
    mkdir -p bin
    curl -sL -o bin/appimagetool \
      https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage \
      && chmod +x bin/appimagetool
  fi
  APPIMAGETOOL=bin/appimagetool
fi
RUNTIME_ARGS=""
[ -n "$RUNTIME_FILE" ] && RUNTIME_ARGS="--runtime-file $RUNTIME_FILE"
if command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  "$APPIMAGETOOL" --comp zstd $RUNTIME_ARGS AppDir "Stiri-${VERSION}-x86_64.AppImage"
else
  echo "appimagetool nu este instalat: https://github.com/AppImage/appimagetool" >&2
  exit 1
fi
echo "Gata: Stiri-${VERSION}-x86_64.AppImage"
