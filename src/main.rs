mod archive;
mod cli;
mod error;
mod io;
mod select;
mod site;

use clap::Parser;
use cli::Args;
use error::{Error, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn prompt_index<R: BufRead, W: Write>(
    prompt: &str,
    choices: usize,
    input: &mut R,
    output: &mut W,
) -> Result<Option<usize>> {
    loop {
        write!(output, "{}", prompt)?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(Some(0));
        }
        if let Ok(n) = trimmed.parse::<usize>() {
            if (1..=choices).contains(&n) {
                return Ok(Some(n - 1));
            }
        }
        writeln!(output, "Invalid choice '{}'.", trimmed)?;
    }
}

fn select_candidate(choices: usize) -> Result<Option<usize>> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let prompt = format!("Select subtitle [1-{}, Enter=1]: ", choices);
    prompt_index(&prompt, choices, &mut stdin.lock(), &mut stdout.lock())
}

fn attempt_range(len: usize, start: usize, interactive: bool) -> Range<usize> {
    let end = if interactive {
        (start + 1).min(len)
    } else {
        len
    };
    start..end
}

fn attempt_error_message(error: &Error, interactive: bool) -> String {
    if interactive {
        format!("Failed: {}", error)
    } else {
        format!("Failed: {}\nTrying next result...", error)
    }
}

fn ensure_language_allowed(mixed_languages: bool, allow_other_languages: bool) -> Result<()> {
    if mixed_languages && !allow_other_languages {
        Err(Error::LanguageMismatch)
    } else {
        Ok(())
    }
}

fn destination_path(subtitle_path: &Path, movie_file: &Path) -> PathBuf {
    let movie_dir = movie_file.parent().unwrap_or(Path::new("."));
    let movie_stem = movie_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("subtitle");
    let ext = subtitle_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt");
    movie_dir.join(format!("{}.{}", movie_stem, ext))
}

fn copy_subtitle(source: &Path, movie_file: &Path, force: bool) -> Result<PathBuf> {
    let destination = destination_path(source, movie_file);
    if force {
        fs::copy(source, &destination)?;
        return Ok(destination);
    }

    let mut input = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Error::DestinationExists(destination.clone())
            } else {
                Error::Io(e)
            }
        })?;
    if let Err(e) = std::io::copy(&mut input, &mut output) {
        drop(output);
        let _ = fs::remove_file(&destination);
        return Err(Error::Io(e));
    }
    Ok(destination)
}

fn choose_archive_path<R: BufRead, W: Write>(
    paths: Vec<PathBuf>,
    base: &Path,
    interactive: bool,
    input: &mut R,
    output: &mut W,
) -> Result<Option<PathBuf>> {
    if paths.len() == 1 {
        return Ok(paths.into_iter().next());
    }
    if !interactive {
        if let Some(first) = paths.first() {
            let relative = first.strip_prefix(base).unwrap_or(first.as_path());
            writeln!(
                output,
                "Using {} (rerun with --interactive to choose).",
                relative.display()
            )?;
        }
        return Ok(paths.into_iter().next());
    }

    for (index, path) in paths.iter().enumerate() {
        let relative = path.strip_prefix(base).unwrap_or(path.as_path());
        writeln!(output, "  {}. {}", index + 1, relative.display())?;
    }
    let prompt = format!("Select archive subtitle [1-{}, Enter=1]: ", paths.len());
    match prompt_index(&prompt, paths.len(), input, output)? {
        Some(index) => Ok(paths.into_iter().nth(index)),
        None => Ok(None),
    }
}

fn select_archive_path(
    paths: Vec<PathBuf>,
    base: &Path,
    interactive: bool,
) -> Result<Option<PathBuf>> {
    if interactive {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        choose_archive_path(paths, base, true, &mut stdin.lock(), &mut stdout.lock())
    } else {
        let stdout = std::io::stdout();
        choose_archive_path(
            paths,
            base,
            false,
            &mut std::io::empty(),
            &mut stdout.lock(),
        )
    }
}

fn run() -> Result<()> {
    let args = Args::parse();
    let z3 = site::language_z3(&args.language)
        .ok_or_else(|| Error::UnsupportedLanguage(args.language.clone()))?;

    let file = args.file();
    let name: String = match args.name() {
        Some(n) => n.to_string(),
        None => {
            let f = file.ok_or_else(|| {
                Error::msg("Provide a movie name, or a movie file to derive it from")
            })?;
            site::name_from_file(f)
        }
    };

    match file {
        Some(f) if !f.is_file() => return Err(Error::MovieNotFound(f.to_path_buf())),
        None if !args.list => {
            return Err(Error::msg(
                "A movie file is required (positional or --movie-file) unless --list is used",
            ))
        }
        _ => {}
    }

    println!("Movie: {}", name);
    if let Some(f) = file {
        println!("Movie file: {}", f.display());
    }
    println!("Language: {}", site::language_name(z3));

    let movie_fps = match file {
        Some(f) => match select::get_fps(f) {
            Ok(fps) => {
                println!("Movie FPS: {:.3}", fps);
                Some(fps)
            }
            Err(e) => {
                eprintln!("Warning: Could not determine FPS: {}", e);
                eprintln!("Proceeding without FPS matching...");
                None
            }
        },
        None => None,
    };

    let client = site::client()?;
    println!("Establishing session...");
    site::warm_session(&client)?;

    let outcome = site::search_smart(&client, &name, z3, args.pages as usize)?;
    if outcome.mixed_languages {
        eprintln!(
            "Warning: no {} subtitles found; results are in other languages",
            site::language_name(z3)
        );
    }
    if outcome.query != name {
        println!("Matched query: {}", outcome.query);
    }

    println!("\nFound {} subtitle entries:", outcome.results.len());
    for (i, r) in outcome.results.iter().enumerate() {
        println!("  {}. {} [{}] (FPS: {})", i + 1, r.title, r.language, r.fps);
    }

    let mut ranked = select::rank_subtitles(&outcome.results, &outcome.query, movie_fps);
    if ranked.is_empty() {
        return Err(Error::NoRelevantCandidates);
    }

    if args.list {
        println!("\nRanked candidates:");
        for (i, (r, m)) in ranked.iter().enumerate() {
            println!(
                "  {}. {} [{}] (FPS: {}, {}) {}",
                i + 1,
                r.title,
                r.language,
                r.fps,
                m.label(),
                r.download_link
            );
        }
        return Ok(());
    }

    ensure_language_allowed(outcome.mixed_languages, args.allow_other_languages)?;
    if !args.interactive && !args.allow_fps_mismatch {
        ranked.retain(|(subtitle, _)| !select::fps_mismatch(movie_fps, &subtitle.fps));
        if ranked.is_empty() {
            return Err(Error::IncompatibleFps);
        }
    }

    let start = if args.interactive {
        match select_candidate(ranked.len())? {
            Some(start) => start,
            None => return Ok(()),
        }
    } else {
        0
    };

    let temp_dir = TempDir::new()?;
    let referer = site::search_url(&outcome.query, outcome.z3_used, 0);
    let mut downloaded: Option<(PathBuf, &site::SubtitleResult)> = None;
    for i in attempt_range(ranked.len(), start, args.interactive) {
        let (subtitle, fps_match) = ranked[i];
        println!(
            "\nTrying: {} [{}] (FPS: {}, {})",
            subtitle.title,
            subtitle.language,
            subtitle.fps,
            fps_match.label()
        );
        let attempt_dir = temp_dir.path().join(format!("attempt-{}", i));
        fs::create_dir_all(&attempt_dir)?;
        match site::download(&client, &subtitle.download_link, &referer)
            .and_then(|bytes| archive::materialize(&bytes, &attempt_dir))
        {
            Ok(paths) => match select_archive_path(paths, &attempt_dir, args.interactive)? {
                Some(path) => {
                    downloaded = Some((path, subtitle));
                    break;
                }
                None => return Ok(()),
            },
            Err(e) => eprintln!("{}", attempt_error_message(&e, args.interactive)),
        }
    }

    let (subtitle_path, subtitle) = downloaded.ok_or(Error::AllCandidatesFailed)?;
    if let Some(target) = movie_fps {
        if select::fps_mismatch(Some(target), &subtitle.fps) {
            eprintln!(
                "Warning: subtitle FPS ({}) differs from movie FPS ({:.3}); timing may be off",
                subtitle.fps, target
            );
        }
    }

    let movie_file = file.expect("validated above");
    let dest_path = copy_subtitle(&subtitle_path, movie_file, args.force)?;

    println!("\n=== SUCCESS ===");
    println!("Subtitle saved to: {}", dest_path.display());
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn prompt_cancels_on_eof_and_defaults_only_on_enter() {
        let mut eof = Cursor::new(Vec::<u8>::new());
        let mut output = Vec::new();
        assert_eq!(
            prompt_index("Pick", 2, &mut eof, &mut output).unwrap(),
            None
        );

        let mut enter = Cursor::new(b"\n".to_vec());
        assert_eq!(
            prompt_index("Pick", 2, &mut enter, &mut output).unwrap(),
            Some(0)
        );
    }

    #[test]
    fn prompt_reprompts_after_invalid_input() {
        let mut input = Cursor::new(b"9\n2\n".to_vec());
        let mut output = Vec::new();
        assert_eq!(
            prompt_index("Pick", 2, &mut input, &mut output).unwrap(),
            Some(1)
        );
    }

    #[test]
    fn interactive_attempts_only_the_selected_candidate() {
        assert_eq!(attempt_range(4, 1, true), 1..2);
        assert_eq!(attempt_range(4, 0, false), 0..4);
    }

    #[test]
    fn interactive_failure_does_not_promise_another_attempt() {
        let error = Error::AllCandidatesFailed;
        assert!(attempt_error_message(&error, false).contains("Trying next result"));
        assert!(!attempt_error_message(&error, true).contains("Trying next result"));
    }

    #[test]
    fn language_fallback_requires_an_explicit_override() {
        assert!(matches!(
            ensure_language_allowed(true, false),
            Err(Error::LanguageMismatch)
        ));
        assert!(ensure_language_allowed(true, true).is_ok());
        assert!(ensure_language_allowed(false, false).is_ok());
    }

    #[test]
    fn copy_refuses_to_overwrite_without_force() {
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("movie.mkv");
        let source = dir.path().join("source.srt");
        let destination = dir.path().join("movie.srt");
        fs::write(&movie, b"movie").unwrap();
        fs::write(&source, b"new").unwrap();
        fs::write(&destination, b"old").unwrap();

        assert!(matches!(
            copy_subtitle(&source, &movie, false),
            Err(Error::DestinationExists(_))
        ));
        assert_eq!(fs::read(destination).unwrap(), b"old");
    }

    #[test]
    fn copy_creates_new_files_and_force_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("movie.mkv");
        let source = dir.path().join("source.srt");
        let destination = dir.path().join("movie.srt");
        fs::write(&movie, b"movie").unwrap();
        fs::write(&source, b"new").unwrap();

        assert_eq!(copy_subtitle(&source, &movie, false).unwrap(), destination);
        assert_eq!(fs::read(&destination).unwrap(), b"new");
        fs::write(&source, b"replacement").unwrap();
        copy_subtitle(&source, &movie, true).unwrap();
        assert_eq!(fs::read(destination).unwrap(), b"replacement");
    }

    #[test]
    fn archive_choice_honors_interactive_selection_and_eof() {
        let dir = tempfile::tempdir().unwrap();
        let paths = vec![dir.path().join("a.srt"), dir.path().join("b.srt")];
        let mut input = Cursor::new(b"2\n".to_vec());
        let mut output = Vec::new();
        assert_eq!(
            choose_archive_path(paths.clone(), dir.path(), true, &mut input, &mut output).unwrap(),
            Some(dir.path().join("b.srt"))
        );

        let mut eof = Cursor::new(Vec::<u8>::new());
        assert_eq!(
            choose_archive_path(paths.clone(), dir.path(), true, &mut eof, &mut output).unwrap(),
            None
        );
        assert_eq!(
            choose_archive_path(paths, dir.path(), false, &mut eof, &mut output).unwrap(),
            Some(dir.path().join("a.srt"))
        );
    }
}
