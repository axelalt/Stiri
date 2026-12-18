# Știri — cititor de știri pentru Linux

Aplicație desktop în Rust (egui), împachetată ca **AppImage**. Agregă știri din surse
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
- Config în `~/.config/newsreader/config.json`

## Build

```bash
cargo build --release --target x86_64-unknown-linux-musl   # binar static
cargo test --release                                        # teste parser (rețea: -- --ignored)
./make-appimage.sh                                          # pachet AppImage
```

## Aplicatie

```bash
chmod +x Stiri-1.0.0-x86_64.AppImage
./Stiri-1.0.0-x86_64.AppImage
```

Binarul este **static (musl)** — rulează pe orice distribuție Linux x86_64 fără
dependențe de sistem; sunt necesare doar X11 sau Wayland (prezente pe orice desktop).
