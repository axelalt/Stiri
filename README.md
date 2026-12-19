# Știri — cititor de știri pentru Linux

Aplicație desktop în Rust (egui), împachetată ca **AppImage** și cu manifest **Flatpak**. Agregă știri din surse
RSS publice, verificate și **fără paywall**, cu **actualizare automată la fiecare oră**
și o interfață modernă, deschisă la culoare.

## Surse incluse (toate cu RSS public, fără abonament)

| Sursă | Feed |
|---|---|
| Mediafax | https://www.mediafax.ro/feed |
| Digi24 | https://www.digi24.ro/rss |
| G4Media | https://www.g4media.ro/feed |
| HotNews | https://hotnews.ro/feed |
| Deutsche Welle | https://rss.dw.com/rdf/rss-en-all |
| BBC News | https://feeds.bbci.co.uk/news/rss.xml |
| The Guardian | https://www.theguardian.com/world/rss (opțional) |
| NPR | https://feeds.npr.org/1001/rss.xml (opțional) |

> Agerpres nu mai publică un RSS oficial propriu (redirectul „rss" duce la un serviciu
> terț), deci nu a fost inclus. Poți adăuga orice feed RSS din UI (*„＋ Adaugă sursă RSS"*).

## Funcții

- Agregare multi-sursă cu deduplicare și sortare cronologică inversă
- Auto-refresh la fiecare oră (+ buton *Actualizează acum*, `Ctrl+R`)
- Filtrare pe sursă, căutare în titluri și descrieri
- Fiecare știre se deschide în browser la click (card complet)
- Cache local: la repornire arată ultimele știri instant
- Personalizare fundal pagină și rezumat: culori clasice, nuanțe pastel și Unt; fonturi Inter, Comic Relief, Roboto, Merriweather, Roboto Mono; scalare HiDPI corectă
- Config în `~/.config/newsreader/config.json`

## Build

Scriptul detectează automat toolchain-ul: folosește **musl** (binar static, portabil)
dacă există, altfel cade pe target-ul standard **gnu** — funcționează pe Fedora, Arch,
Debian, Ubuntu etc.

```bash
./make-appimage.sh                 # build + pachetare (necesită cargo)
APPIMAGETOOL=./bin/appimagetool ./make-appimage.sh   # dacă appimagetool nu e în PATH
```

Variabile utile: `TARGET=x86_64-unknown-linux-gnu` forțează target-ul,
`RUNTIME_FILE=/cale/runtime-x86_64` evită descărcarea runtime-ului de către appimagetool.

### Flatpak

Manifestul se află în `flatpak/ro.stiri.NewsReader.json`. Instalează extensia Rust corespunzătoare versiunii runtime:

```bash
flatpak install --user flathub org.freedesktop.Sdk.Extension.rust-stable//24.08
```

Dintr-o copie curată a repository-ului:

```bash
flatpak-builder --user --install --force-clean --state-dir=/tmp/stiri-flatpak-state /tmp/stiri-flatpak-build flatpak/ro.stiri.NewsReader.json
flatpak run ro.stiri.NewsReader
```

Build-ul necesită `flatpak-builder`, SDK/runtime `org.freedesktop.Sdk` și `org.freedesktop.Platform` 24.08, precum și acces la rețea pentru dependințele Rust.

### Fedora (pass cu pas)

```bash
. "$HOME/.cargo/env"                     # după instalarea rustup, în sesiunea curentă
sudo dnf install -y gcc curl git
mkdir -p bin && curl -sL -o bin/appimagetool \
  https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x bin/appimagetool
APPIMAGETOOL=./bin/appimagetool ./make-appimage.sh
```

(opțional, pentru binar static: `sudo dnf install -y musl-libc-devel musl-gcc` apoi
`rustup target add x86_64-unknown-linux-musl`)

## Aplicatie

```bash
chmod +x Stiri-1.0.0-x86_64.AppImage
./Stiri-1.0.0-x86_64.AppImage
```

Binarul este **static (musl)** — rulează pe orice distribuție Linux x86_64 fără
dependențe de sistem; sunt necesare doar X11 sau Wayland (prezente pe orice desktop).
