# subtitle-download

Command-line tool that searches [titrari.ro](https://www.titrari.ro) for movie subtitles, ranks the hits against the video, and saves the chosen subtitle next to the movie file.

Give it a release filename such as `The.Matrix.1999.1080p.BluRay.x264.mkv`. It strips scene tags, searches, prefers the closest title and frame rate, downloads the archive, and writes `The.Matrix.1999.1080p.BluRay.x264.srt` (or `.ass`, `.ssa`, `.sub`, `.smi`) into the same directory.

## Requirements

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

## Install

Download a build from the [GitHub releases](https://github.com/ovisan/subtitle-download/releases):

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `subtitle-download-<version>-x86_64-linux.tar.gz` |
| Windows x86_64 | `subtitle-download-<version>-x86_64-windows.zip` |

The Linux archive contains a static `subtitle-download` binary. The Windows archive contains `subtitle-download.exe`. Each archive has a matching `.sha256` file. Put the binary on your `PATH`.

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

## Usage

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

### Options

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

## How a download is chosen

1. The filename is cleaned into a title. Dots and underscores become spaces, and release tags (`1080p`, `BluRay`, `x264`, and similar) are dropped. `The.Matrix.1999.1080p.BluRay.x264-GRP.mkv` becomes `The Matrix 1999`.
2. If that query has no hits, shorter variants are tried: the trailing year is removed, then a leading article (`the`, `a`, `an`).
3. If the requested language has no hits, the search is repeated across all languages. A download from that fallback is refused unless you pass `--allow-other-languages`. `--list` still prints the fallback results.
4. Remaining hits are ranked by title first, then by how close the subtitle frame rate is to the movie. Unrelated titles are dropped. An exact frame-rate match is within 0.1 FPS; an approximate match is within 1 FPS.
5. In the default mode, candidates whose frame rate is off by 1 FPS or more are skipped. `--allow-fps-mismatch` keeps them, and `--interactive` lets you choose them. If `ffprobe` cannot read the movie, this filter is not applied.
6. Candidates are tried in rank order until one archive extracts a subtitle. With `--interactive`, only the entry you select is tried. Several subtitle files in one archive are ordered `srt`, `ass`, `ssa`, `sub`, `smi`. The first is used unless you pick another with `--interactive`.
7. The file is copied beside the movie, using the movie's name and the subtitle's extension. An existing destination is left untouched unless you pass `--force`.

A mismatch that was allowed through is printed as a warning, because the subtitle timing may be wrong.

## Development

```sh
cargo test
```

Search parsing is covered with saved titrari.ro result pages in `tests/fixtures/`. Archive, ranking, and command-line behavior have their own tests and do not call the site.

## Scope

This is an unofficial client for titrari.ro. It is not affiliated with that site. Use it in line with the site's terms, and treat downloaded subtitles as third-party material with their own rights.
