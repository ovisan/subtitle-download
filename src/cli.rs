use clap::Parser;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(name = "subtitle-download")]
#[command(version)]
#[command(about = "Fetch subtitles for movies from titrari.ro")]
pub struct Args {
    /// Movie file (positional, or --movie-file)
    #[arg(long, value_name = "FILE")]
    pub movie_file: Option<PathBuf>,

    /// Movie file (positional form)
    #[arg(value_name = "MOVIE_FILE", conflicts_with = "movie_file")]
    pub movie_file_pos: Option<PathBuf>,

    /// Movie name to search for; derived from the filename when omitted
    #[arg(long)]
    pub movie_name: Option<String>,

    /// Subtitle language: en, ro, es, de, it, pt, fr, cs, ru, hu, or all
    #[arg(long, short, default_value = "en")]
    pub language: String,

    /// Only list search results, do not download
    #[arg(long)]
    pub list: bool,

    /// Pick interactively from the ranked search results and archive members
    #[arg(long, short)]
    pub interactive: bool,

    /// Allow downloads after the search falls back to other languages
    #[arg(long)]
    pub allow_other_languages: bool,

    /// Allow non-interactive downloads with a known FPS mismatch
    #[arg(long)]
    pub allow_fps_mismatch: bool,

    /// Overwrite an existing destination subtitle
    #[arg(long)]
    pub force: bool,

    /// Search result pages to fetch (20 results per page)
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=10))]
    pub pages: u8,
}

impl Args {
    pub fn file(&self) -> Option<&Path> {
        self.movie_file
            .as_deref()
            .or(self.movie_file_pos.as_deref())
    }

    pub fn name(&self) -> Option<&str> {
        self.movie_name.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn accepts_common_positional_movie_file() {
        let args = Args::try_parse_from(["subtitle-download", "movie.mkv"]).unwrap();
        assert_eq!(args.file(), Some(Path::new("movie.mkv")));
        assert_eq!(args.name(), None);
    }

    #[test]
    fn rejects_ambiguous_second_positional() {
        assert!(Args::try_parse_from(["subtitle-download", "movie.mkv", "Movie Name"]).is_err());
    }

    #[test]
    fn accepts_name_only_list_and_safety_flags() {
        let args = Args::try_parse_from([
            "subtitle-download",
            "--movie-name",
            "Inception",
            "--list",
            "--allow-other-languages",
            "--allow-fps-mismatch",
            "--force",
        ])
        .unwrap();
        assert_eq!(args.name(), Some("Inception"));
        assert!(args.file().is_none());
        assert!(args.list);
        assert!(args.allow_other_languages);
        assert!(args.allow_fps_mismatch);
        assert!(args.force);
    }
}
