# subtitle-download

[Română](#ro) · [English](#en)

<a id="ro"></a>

## Română

### Utilizare

```sh
subtitle-download [OPTIONS] [MOVIE_FILE]
```

Descarcă subtitrări în engleză pentru un fișier local. Numele filmului este luat din numele fișierului.

```sh
subtitle-download ~/Movies/Inception.2010.1080p.BluRay.mkv
```

Același fișier, cu titlu explicit și subtitrări în română:

```sh
subtitle-download --movie-file ~/Movies/Inception.2010.1080p.BluRay.mkv \
  --movie-name "Inception" \
  --language ro
```

Afișează rezultatele ordonate, fără descărcare. În acest mod fișierul filmului este opțional.

```sh
subtitle-download --movie-name "The Matrix" --language en --list
```

Alegi un rezultat și, când arhiva are mai multe fișiere de subtitrare, unul dintre ele. Enter acceptă prima variantă. Închiderea intrării anulează.

```sh
subtitle-download -i ~/Movies/The.Matrix.1999.1080p.BluRay.mkv
```

#### Opțiuni

| Opțiune | Descriere |
| --- | --- |
| `[MOVIE_FILE]` | Fișierul filmului. Se acceptă și ca `--movie-file <FILE>`. |
| `--movie-name <NAME>` | Titlul căutat. Dacă lipsește, este dedus din numele fișierului. |
| `-l, --language <LANGUAGE>` | `en` (implicit), `ro`, `es`, `de`, `it`, `pt`, `fr`, `cs`, `ru`, `hu` sau `all`. Sunt acceptate și numele întregi, cum ar fi `english` și `romanian`. |
| `--list` | Afișează rezultatele ordonate și se oprește. Nu descarcă. |
| `-i, --interactive` | Alegi un rezultat al căutării și, când arhiva conține mai multe fișiere de subtitrare, unul dintre ele. |
| `--allow-other-languages` | Permite descărcarea după ce căutarea a trecut la alte limbi decât cea cerută. |
| `--allow-fps-mismatch` | Permite, în mod neinteractiv, descărcarea când rata de cadre diferă cu 1 FPS sau mai mult. |
| `--force` | Înlocuiește o subtitrare deja existentă lângă film. Fără acest flag programul se oprește dacă fișierul există. |
| `--pages <N>` | Pagini de rezultate, de la 1 la 10. Fiecare pagină are până la 20 de intrări. Implicit: `1`. |

`--movie-file` și calea pozițională nu pot fi date împreună. Un al doilea argument pozițional este respins; titlul se dă cu `--movie-name`.

Comanda caută pe [titrari.ro](https://www.titrari.ro), ordonează rezultatele față de video și salvează subtitrarea aleasă lângă fișierul filmului. Un nume ca `The.Matrix.1999.1080p.BluRay.x264.mkv` devine o căutare pentru acel film, iar subtitrarea este scrisă lângă el ca `.srt`, `.ass`, `.ssa`, `.sub` sau `.smi`.

### Instalare

Descarcă o compilare din [versiunile GitHub](https://github.com/ovisan/subtitle-download/releases):

| Platformă | Arhivă |
| --- | --- |
| Linux x86_64 | `subtitle-download-<version>-x86_64-linux.tar.gz` |
| macOS Apple Silicon | `subtitle-download-<version>-aarch64-macos.tar.gz` |
| Windows x86_64 | `subtitle-download-<version>-x86_64-windows.zip` |

Arhiva Linux conține binarul static `subtitle-download`. Arhiva macOS este pentru Apple Silicon și conține `subtitle-download`. Arhiva Windows conține `subtitle-download.exe`. Fiecare arhivă are un fișier `.sha256` pereche. Pune binarul în `PATH`.

Binarul de macOS nu este notarizat. Dacă macOS îl blochează după descărcare, rulează `xattr -d com.apple.quarantine subtitle-download`.

Ca să compilezi dintr-o clonă:

```sh
cargo install --path .
```

Sau:

```sh
cargo build --release
```

Binarul este `target/release/subtitle-download` (și `subtitle-download.exe` pe Windows).

O versiune este publicată când se împinge un tag `v*`, de exemplu `v0.1.0`. Versiunea din tag trebuie să coincidă cu `version` din `Cargo.toml`.

### Cerințe

- Acces la rețea către titrari.ro
- [Rust](https://www.rust-lang.org/) 1.80 sau mai nou, doar dacă compilezi din sursă

Unelte opționale, folosite doar când descărcarea are nevoie de ele:

| Unealtă | La ce folosește |
| --- | --- |
| `ffprobe` (FFmpeg) | Citește rata de cadre a filmului, ca rezultatele să poată fi ordonate și filtrate |
| `unrar` | Extrage arhive RAR |
| `7z` sau `7zz` (7-Zip) | Extrage arhive 7z |
| `unar` și `lsar` | Extrage arhive ACE |

Arhivele zip și fișierele de subtitrare simple sunt tratate de program. Fără `ffprobe`, căutarea merge în continuare, iar potrivirea ratei de cadre este sărită.

Pe macOS:

```sh
brew install ffmpeg unrar sevenzip unar
```

### Cum se alege descărcarea

1. Numele fișierului este curățat într-un titlu. Punctele și underscore-urile devin spații, iar etichetele de release (`1080p`, `BluRay`, `x264` și altele asemănătoare) sunt eliminate. `The.Matrix.1999.1080p.BluRay.x264-GRP.mkv` devine `The Matrix 1999`.
2. Dacă interogarea nu are rezultate, se încearcă variante mai scurte: se scoate anul de la final, apoi un articol de la început (`the`, `a`, `an`).
3. Dacă limba cerută nu are rezultate, căutarea se repetă în toate limbile. O descărcare din această rezervă este refuzată dacă nu dai `--allow-other-languages`. `--list` afișează totuși rezultatele din rezervă.
4. Rezultatele rămase sunt ordonate întâi după titlu, apoi după cât de apropiată este rata de cadre a subtitrării de cea a filmului. Titlurile fără legătură sunt eliminate. O potrivire exactă este în limita a 0,1 FPS; o potrivire aproximativă este în limita a 1 FPS.
5. În modul implicit, candidații a căror rată de cadre diferă cu 1 FPS sau mai mult sunt săriți. `--allow-fps-mismatch` îi păstrează, iar `--interactive` îți permite să îi alegi. Dacă `ffprobe` nu poate citi filmul, acest filtru nu se aplică.
6. Candidații sunt încercați în ordinea rangului până când o arhivă scoate o subtitrare. Cu `--interactive` se încearcă doar intrarea aleasă. Mai multe fișiere de subtitrare dintr-o arhivă sunt ordonate `srt`, `ass`, `ssa`, `sub`, `smi`. Se folosește primul, dacă nu alegi altul cu `--interactive`.
7. Fișierul este copiat lângă film, cu numele filmului și extensia subtitrării. O destinație existentă rămâne neatinsă dacă nu dai `--force`.

O nepotrivire permisă este afișată ca avertisment, pentru că sincronizarea subtitrării poate fi greșită.

### Dezvoltare

```sh
cargo test
```

Parsarea căutării este acoperită cu pagini salvate de rezultate titrari.ro din `tests/fixtures/`. Arhivele, ordonarea și comportamentul liniei de comandă au teste proprii și nu apelează site-ul.

### Precizări

Acesta este un client neoficial pentru titrari.ro. Nu este afiliat cu site-ul. Folosește-l în acord cu termenii site-ului și tratează subtitrările descărcate ca material al unor terți, cu drepturile lor.

<a id="en"></a>

## English

### Usage

```sh
subtitle-download [OPTIONS] [MOVIE_FILE]
```

Download English subtitles for a local file. The movie name is taken from the filename.

```sh
subtitle-download ~/Movies/Inception.2010.1080p.BluRay.mkv
```

The same file, with an explicit title and Romanian subtitles:

```sh
subtitle-download --movie-file ~/Movies/Inception.2010.1080p.BluRay.mkv \
  --movie-name "Inception" \
  --language ro
```

List ranked matches without downloading. A movie file is optional in this mode.

```sh
subtitle-download --movie-name "The Matrix" --language en --list
```

Pick one result, and one file inside the archive, yourself. Press Enter to accept the first choice. End the input to cancel.

```sh
subtitle-download -i ~/Movies/The.Matrix.1999.1080p.BluRay.mkv
```

#### Options

| Flag | Description |
| --- | --- |
| `[MOVIE_FILE]` | Movie file. Also accepted as `--movie-file <FILE>`. |
| `--movie-name <NAME>` | Search title. When omitted, it is derived from the filename. |
| `-l, --language <LANGUAGE>` | `en` (default), `ro`, `es`, `de`, `it`, `pt`, `fr`, `cs`, `ru`, `hu`, or `all`. Full names such as `english` and `romanian` are accepted too. |
| `--list` | Print ranked results and stop. Does not download. |
| `-i, --interactive` | Choose one search result and, when an archive holds several subtitle files, one of those files. |
| `--allow-other-languages` | Download after the search had to fall back to languages other than the one requested. |
| `--allow-fps-mismatch` | Download in non-interactive mode even when the subtitle frame rate differs from the movie by 1 FPS or more. |
| `--force` | Replace an existing subtitle next to the movie. Without this flag the program stops if that file is already there. |
| `--pages <N>` | Result pages to fetch, from 1 to 10. Each page has up to 20 entries. Default: `1`. |

`--movie-file` and the positional movie path cannot be passed together. A second positional argument is rejected; pass the title with `--movie-name`.

The command searches [titrari.ro](https://www.titrari.ro), ranks the hits against the video, and saves the chosen subtitle next to the movie file. A name such as `The.Matrix.1999.1080p.BluRay.x264.mkv` becomes a search for that movie, and the subtitle is written beside it as `.srt`, `.ass`, `.ssa`, `.sub`, or `.smi`.

### Install

Download a build from the [GitHub releases](https://github.com/ovisan/subtitle-download/releases):

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `subtitle-download-<version>-x86_64-linux.tar.gz` |
| macOS Apple Silicon | `subtitle-download-<version>-aarch64-macos.tar.gz` |
| Windows x86_64 | `subtitle-download-<version>-x86_64-windows.zip` |

The Linux archive contains a static `subtitle-download` binary. The macOS archive is for Apple Silicon and contains `subtitle-download`. The Windows archive contains `subtitle-download.exe`. Each archive has a matching `.sha256` file. Put the binary on your `PATH`.

The macOS binary is not notarized. If macOS blocks it after download, run `xattr -d com.apple.quarantine subtitle-download`.

To build from a clone instead:

```sh
cargo install --path .
```

Or:

```sh
cargo build --release
```

The binary is `target/release/subtitle-download` (and `subtitle-download.exe` on Windows).

A release is published when a `v*` tag is pushed, for example `v0.1.0`. The tag version should match `version` in `Cargo.toml`.

### Requirements

- Network access to titrari.ro
- [Rust](https://www.rust-lang.org/) 1.80 or newer, only if you build from source

Optional tools, used only when a download needs them:

| Tool | Used for |
| --- | --- |
| `ffprobe` (FFmpeg) | Read the movie frame rate so results can be ranked and filtered |
| `unrar` | Extract RAR archives |
| `7z` or `7zz` (7-Zip) | Extract 7z archives |
| `unar` and `lsar` | Extract ACE archives |

Zip archives and plain subtitle files are handled by the program itself. Without `ffprobe`, the search still runs and frame-rate matching is skipped.

On macOS:

```sh
brew install ffmpeg unrar sevenzip unar
```

### How a download is chosen

1. The filename is cleaned into a title. Dots and underscores become spaces, and release tags (`1080p`, `BluRay`, `x264`, and similar) are dropped. `The.Matrix.1999.1080p.BluRay.x264-GRP.mkv` becomes `The Matrix 1999`.
2. If that query has no hits, shorter variants are tried: the trailing year is removed, then a leading article (`the`, `a`, `an`).
3. If the requested language has no hits, the search is repeated across all languages. A download from that fallback is refused unless you pass `--allow-other-languages`. `--list` still prints the fallback results.
4. Remaining hits are ranked by title first, then by how close the subtitle frame rate is to the movie. Unrelated titles are dropped. An exact frame-rate match is within 0.1 FPS; an approximate match is within 1 FPS.
5. In the default mode, candidates whose frame rate is off by 1 FPS or more are skipped. `--allow-fps-mismatch` keeps them, and `--interactive` lets you choose them. If `ffprobe` cannot read the movie, this filter is not applied.
6. Candidates are tried in rank order until one archive extracts a subtitle. With `--interactive`, only the entry you select is tried. Several subtitle files in one archive are ordered `srt`, `ass`, `ssa`, `sub`, `smi`. The first is used unless you pick another with `--interactive`.
7. The file is copied beside the movie, using the movie's name and the subtitle's extension. An existing destination is left untouched unless you pass `--force`.

A mismatch that was allowed through is printed as a warning, because the subtitle timing may be wrong.

### Development

```sh
cargo test
```

Search parsing is covered with saved titrari.ro result pages in `tests/fixtures/`. Archive, ranking, and command-line behavior have their own tests and do not call the site.

### Scope

This is an unofficial client for titrari.ro. It is not affiliated with that site. Use it in line with the site's terms, and treat downloaded subtitles as third-party material with their own rights.
