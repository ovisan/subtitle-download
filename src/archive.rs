//! Archive sniffing, extraction, and subtitle file discovery.

use crate::error::{Error, Result};
use crate::io::wait_capped;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const MAX_ARCHIVE_ENTRIES: usize = 512;
const MAX_UNCOMPRESSED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_COMMAND_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Rar,
    SevenZ,
    Ace,
}

pub fn detect_archive(magic: &[u8]) -> Option<ArchiveKind> {
    if magic.starts_with(b"Rar!\x1a\x07") {
        Some(ArchiveKind::Rar)
    } else if magic.starts_with(b"PK\x03\x04")
        || magic.starts_with(b"PK\x05\x06")
        || magic.starts_with(b"PK\x07\x08")
    {
        Some(ArchiveKind::Zip)
    } else if magic.starts_with(b"7z\xbc\xaf\x27\x1c") {
        Some(ArchiveKind::SevenZ)
    } else if magic.len() >= 14 && &magic[7..14] == b"**ACE**" {
        Some(ArchiveKind::Ace)
    } else {
        None
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(bytes).to_lowercase();
    head.contains("<html") || head.contains("<!doctype")
}

/// Text check that also accepts legacy single-byte encodings (e.g. Latin-1
/// subtitles): no NUL or control bytes other than whitespace.
fn looks_like_text(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|&b| matches!(b, b'\n' | b'\r' | b'\t') || (0x20..=0xFF).contains(&b))
}

fn check_archive_limits(entries: usize, total_bytes: u64) -> Result<()> {
    if entries > MAX_ARCHIVE_ENTRIES {
        return Err(Error::TooManyEntries {
            limit: MAX_ARCHIVE_ENTRIES,
        });
    }
    if total_bytes > MAX_UNCOMPRESSED_BYTES {
        return Err(Error::ArchiveTooLarge {
            limit: MAX_UNCOMPRESSED_BYTES,
        });
    }
    Ok(())
}

fn parse_7z_listing(listing: &str) -> Result<(usize, u64)> {
    let mut in_entries = false;
    let mut entries = 0usize;
    let mut total_bytes = 0u64;
    for line in listing.lines() {
        let line = line.trim();
        if line == "----------" {
            in_entries = true;
            continue;
        }
        if !in_entries {
            continue;
        }
        if line.starts_with("Path = ") {
            entries += 1;
            check_archive_limits(entries, total_bytes)?;
        }
        if let Some(size) = line.strip_prefix("Size = ") {
            let size = size
                .trim()
                .parse::<u64>()
                .map_err(|_| Error::msg("Invalid file size in 7z archive listing"))?;
            total_bytes = total_bytes.saturating_add(size);
            check_archive_limits(entries, total_bytes)?;
        }
    }
    if !in_entries {
        return Err(Error::msg("Could not parse 7z archive listing"));
    }
    Ok((entries, total_bytes))
}

fn parse_rar_listing(listing: &str) -> Result<(usize, u64)> {
    let mut entries = 0usize;
    let mut types = 0usize;
    let mut total_bytes = 0u64;
    for line in listing.lines() {
        let line = line.trim();
        if line.starts_with("Name:") {
            entries += 1;
            check_archive_limits(entries, total_bytes)?;
        } else if line.starts_with("Type:") {
            types += 1;
        } else if let Some(size) = line.strip_prefix("Size:") {
            let size = size
                .trim()
                .parse::<u64>()
                .map_err(|_| Error::msg("Invalid file size in RAR archive listing"))?;
            total_bytes = total_bytes.saturating_add(size);
            check_archive_limits(entries, total_bytes)?;
        }
    }
    if entries != types {
        return Err(Error::msg("Incomplete RAR archive listing"));
    }
    Ok((entries, total_bytes))
}

fn parse_lsar_listing(listing: &[u8]) -> Result<(usize, u64)> {
    let value: serde_json::Value = serde_json::from_slice(listing)
        .map_err(|e| Error::msg(format!("Failed to parse archive listing: {e}")))?;
    let contents = value
        .get("lsarContents")
        .and_then(|contents| contents.as_array())
        .ok_or_else(|| Error::msg("Archive listing has no lsarContents array"))?;
    let entries = contents.len();
    check_archive_limits(entries, 0)?;
    let mut total_bytes = 0u64;
    for entry in contents {
        let is_directory = entry
            .get("XADIsDirectory")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        match entry.get("XADFileSize").and_then(|value| value.as_u64()) {
            Some(size) => {
                total_bytes = total_bytes.saturating_add(size);
                check_archive_limits(entries, total_bytes)?;
            }
            None if is_directory => {}
            None => return Err(Error::msg("Archive listing is missing a file size")),
        }
    }
    Ok((entries, total_bytes))
}

fn check_zip_limits(archive: &mut zip::ZipArchive<fs::File>) -> Result<()> {
    let entries = archive.len();
    check_archive_limits(entries, 0)?;
    let mut total_bytes = 0u64;
    for index in 0..entries {
        let entry = archive
            .by_index(index)
            .map_err(|e| Error::msg(format!("Failed to inspect zip entry: {e}")))?;
        total_bytes = total_bytes.saturating_add(entry.size());
        check_archive_limits(entries, total_bytes)?;
    }
    Ok(())
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let file = fs::File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| Error::msg(format!("Failed to read zip archive: {}", e)))?;
    check_zip_limits(&mut archive)?;
    // extract() rejects entry paths that escape the destination (Zip Slip).
    archive
        .extract(dest_dir)
        .map_err(|e| Error::msg(format!("Failed to extract zip archive: {}", e)))?;
    Ok(())
}

fn spawn_capped(tool: &str, command: &mut Command) -> Result<Output> {
    let child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::ToolMissing {
                    tool: tool.to_string(),
                    hint: install_hint(tool),
                }
            } else {
                Error::ToolSpawn {
                    tool: tool.to_string(),
                    source: e,
                }
            }
        })?;
    wait_capped(child, MAX_COMMAND_OUTPUT_BYTES)
}

fn ensure_success(tool: &str, output: &Output) -> Result<()> {
    if output.status.success() {
        return Ok(());
    }
    let details = if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    Err(Error::ToolFailed {
        tool: tool.to_string(),
        stderr: String::from_utf8_lossy(details).into_owned(),
    })
}

fn install_hint(tool: &str) -> String {
    match tool {
        "unrar" => "Install it (e.g. brew install unrar)".to_string(),
        "unar" | "lsar" => {
            "Install The Unarchiver command-line tools (e.g. brew install unar)".to_string()
        }
        _ => format!("Install {} (e.g. brew install sevenzip)", tool),
    }
}

fn check_rar_limits(archive_path: &Path) -> Result<()> {
    let mut command = Command::new("unrar");
    command
        .args(["vt", "-c-", "-cfg-", "-p-", "-y"])
        .arg(archive_path)
        .env("LC_ALL", "C");
    let output = spawn_capped("unrar", &mut command)?;
    ensure_success("unrar", &output)?;
    parse_rar_listing(&String::from_utf8_lossy(&output.stdout)).map(|_| ())
}

fn extract_rar(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    check_rar_limits(archive_path)?;
    // unrar only treats the last argument as a directory when it ends with a separator.
    let mut dest = dest_dir.as_os_str().to_os_string();
    dest.push(std::path::MAIN_SEPARATOR_STR);
    let mut command = Command::new("unrar");
    command
        .args(["x", "-o+", "-y", "-p-", "-cfg-"])
        .arg(archive_path)
        .arg(dest);
    let output = spawn_capped("unrar", &mut command)?;
    ensure_success("unrar", &output)
}

fn check_7z_limits(archive_path: &Path) -> Result<()> {
    for tool in ["7z", "7zz"] {
        let mut command = Command::new(tool);
        command.arg("l").arg("-slt").arg("-y").arg(archive_path);
        match spawn_capped(tool, &mut command) {
            Ok(output) => {
                ensure_success(tool, &output)?;
                return parse_7z_listing(&String::from_utf8_lossy(&output.stdout)).map(|_| ());
            }
            Err(Error::ToolMissing { .. }) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::ToolMissing {
        tool: "7z".to_string(),
        hint: "Neither 7z nor 7zz found. Install 7-Zip (e.g. brew install sevenzip)".to_string(),
    })
}

fn extract_7z(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    check_7z_limits(archive_path)?;
    // 7z requires the output directory joined to the switch: -o<dir>.
    let mut out_switch = OsString::from("-o");
    out_switch.push(dest_dir);
    for tool in ["7z", "7zz"] {
        let mut command = Command::new(tool);
        command
            .arg("x")
            .arg("-y")
            .arg(&out_switch)
            .arg(archive_path);
        match spawn_capped(tool, &mut command) {
            Ok(output) => return ensure_success(tool, &output),
            Err(Error::ToolMissing { .. }) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::ToolMissing {
        tool: "7z".to_string(),
        hint: "Neither 7z nor 7zz found. Install 7-Zip (e.g. brew install sevenzip)".to_string(),
    })
}

fn check_ace_limits(archive_path: &Path) -> Result<()> {
    let mut command = Command::new("lsar");
    command.args(["-json", "-no-recursion"]).arg(archive_path);
    let output = spawn_capped("lsar", &mut command)?;
    ensure_success("lsar", &output)?;
    parse_lsar_listing(&output.stdout).map(|_| ())
}

fn extract_ace(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    check_ace_limits(archive_path)?;
    let mut command = Command::new("unar");
    command
        .args(["-q", "-D", "-f"])
        .arg("-o")
        .arg(dest_dir)
        .arg(archive_path);
    let output = spawn_capped("unar", &mut command)?;
    ensure_success("unar", &output)
}

const SUBTITLE_EXTS: &[&str] = &["srt", "ass", "ssa", "sub", "smi"];

#[derive(Default)]
struct ExtractStats {
    entries: usize,
    total_bytes: u64,
}

impl ExtractStats {
    fn add_entry(&mut self, size: u64) -> Result<()> {
        self.entries += 1;
        self.total_bytes = self.total_bytes.saturating_add(size);
        check_archive_limits(self.entries, self.total_bytes)
    }
}

fn collect_subtitles(dir: &Path, out: &mut Vec<PathBuf>, stats: &mut ExtractStats) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(Error::msg(format!(
                "Archive contains an unsupported symbolic link: {}",
                path.display()
            )));
        }
        if file_type.is_dir() {
            stats.add_entry(0)?;
            collect_subtitles(&path, out, stats)?;
        } else if file_type.is_file() {
            stats.add_entry(entry.metadata()?.len())?;
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if SUBTITLE_EXTS
                    .iter()
                    .any(|candidate| ext.eq_ignore_ascii_case(candidate))
                {
                    out.push(path);
                }
            }
        } else {
            return Err(Error::msg(format!(
                "Archive contains an unsupported file type: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn subtitle_ext_priority(path: &Path) -> usize {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(|e| {
            SUBTITLE_EXTS
                .iter()
                .position(|candidate| e.eq_ignore_ascii_case(candidate))
        })
        .unwrap_or(SUBTITLE_EXTS.len())
}

/// Write downloaded bytes into `dest_dir`, extract if archived, and return
/// every subtitle file found in deterministic preference order.
pub fn materialize(bytes: &[u8], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    if bytes.is_empty() {
        return Err(Error::msg("Downloaded file is empty"));
    }
    println!("Downloaded {} bytes", bytes.len());

    let archive_path = dest_dir.join("subtitle.archive");
    fs::write(&archive_path, bytes)?;

    let Some(kind) = detect_archive(bytes) else {
        // Some entries are served as plain subtitle files instead of archives.
        let head = &bytes[..bytes.len().min(512)];
        if !looks_like_text(head) || looks_like_html(head) {
            return Err(Error::msg(format!(
                "Unknown archive format (server may have returned an error page). First bytes: {:?}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(16)])
            )));
        }
        let ext = if head.windows(13).any(|w| w == b"[Script Info]") {
            "ass"
        } else {
            "srt"
        };
        let direct_path = dest_dir.join(format!("subtitle.{}", ext));
        fs::rename(&archive_path, &direct_path)?;
        println!("Download is a plain subtitle file");
        return Ok(vec![direct_path]);
    };

    match kind {
        ArchiveKind::Zip => extract_zip(&archive_path, dest_dir)?,
        ArchiveKind::Rar => extract_rar(&archive_path, dest_dir)?,
        ArchiveKind::SevenZ => extract_7z(&archive_path, dest_dir)?,
        ArchiveKind::Ace => extract_ace(&archive_path, dest_dir)?,
    }
    fs::remove_file(&archive_path)?;

    let mut subtitles = Vec::new();
    let mut stats = ExtractStats::default();
    collect_subtitles(dest_dir, &mut subtitles, &mut stats)?;
    if subtitles.is_empty() {
        return Err(Error::msg("No subtitle file found in archive"));
    }
    subtitles.sort_by_cached_key(|path| {
        let relative = path
            .strip_prefix(dest_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .to_lowercase();
        (subtitle_ext_priority(path), relative)
    });
    if subtitles.len() > 1 {
        println!("Found {} subtitle files", subtitles.len());
    }
    Ok(subtitles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            for (name, contents) in files {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                std::io::Write::write_all(&mut writer, contents).unwrap();
            }
            writer.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn detects_archive_formats_from_magic() {
        assert_eq!(
            detect_archive(b"Rar!\x1a\x07\x01\x00"),
            Some(ArchiveKind::Rar)
        );
        assert_eq!(detect_archive(b"Rar!\x1a\x07\x00"), Some(ArchiveKind::Rar));
        assert_eq!(detect_archive(b"PK\x03\x04rest"), Some(ArchiveKind::Zip));
        assert_eq!(
            detect_archive(b"7z\xbc\xaf\x27\x1c"),
            Some(ArchiveKind::SevenZ)
        );
        assert_eq!(
            detect_archive(b"\xc0\xfb\x2c\x00\x00\x00\x81**ACE**"),
            Some(ArchiveKind::Ace)
        );
        assert_eq!(detect_archive(b"<html>error"), None);
        assert_eq!(detect_archive(b""), None);
    }

    #[test]
    fn distinguishes_text_from_binary_and_html() {
        assert!(looks_like_text(b"1\r\n00:00:35,301 --> 00:00:40,364\r\n"));
        assert!(looks_like_text(b"caf\xe9"));
        assert!(!looks_like_text(b"Rar!\x1a\x07\x01\x00"));
        assert!(!looks_like_text(b""));
        assert!(looks_like_html(b"<!DOCTYPE html><html>"));
        assert!(!looks_like_html(b"1\r\n00:00:35,301 -->"));
    }

    #[test]
    fn materializes_plain_srt_payload() {
        let dir = tempfile::tempdir().unwrap();
        let srt = b"1\r\n00:00:01,000 --> 00:00:02,000\r\nHello\r\n";
        let paths = materialize(srt, dir.path()).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].extension().unwrap(), "srt");
        assert_eq!(fs::read(&paths[0]).unwrap(), srt);
    }

    #[test]
    fn materializes_zip_payload() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = zip_bytes(&[("movie.srt", b"1\r\n00:00:01,000 --> 00:00:02,000\r\nHi\r\n")]);
        let paths = materialize(&bytes, dir.path()).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].file_name().unwrap(), "movie.srt");
    }

    #[test]
    fn returns_all_subtitles_in_deterministic_order() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = zip_bytes(&[
            ("z/movie.srt", b"z"),
            ("a/movie.ass", b"a"),
            ("a/movie.srt", b"a"),
        ]);
        let paths = materialize(&bytes, dir.path()).unwrap();
        let names: Vec<String> = paths
            .iter()
            .map(|path| {
                path.strip_prefix(dir.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(names, ["a/movie.srt", "z/movie.srt", "a/movie.ass"]);
    }

    #[test]
    fn enforces_archive_entry_and_size_boundaries() {
        assert!(check_archive_limits(MAX_ARCHIVE_ENTRIES, MAX_UNCOMPRESSED_BYTES).is_ok());
        assert!(check_archive_limits(MAX_ARCHIVE_ENTRIES + 1, 0).is_err());
        assert!(check_archive_limits(1, MAX_UNCOMPRESSED_BYTES + 1).is_err());
    }

    #[test]
    fn rejects_zip_archives_with_too_many_entries_before_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            for i in 0..=MAX_ARCHIVE_ENTRIES {
                writer
                    .start_file(format!("{i}.txt"), zip::write::SimpleFileOptions::default())
                    .unwrap();
            }
            writer.finish().unwrap();
        }
        let err = materialize(&buf.into_inner(), dir.path()).unwrap_err();
        assert!(err.to_string().contains("entries"));
        assert!(!dir.path().join("0.txt").exists());
    }

    #[test]
    fn parses_7z_technical_listings() {
        let listing = r#"
Path = sample.7z
Type = 7z
Physical Size = 160
----------
Path = movie.srt
Size = 38
Packed Size = 38
----------
Path = folder
Folder = +
"#;
        assert_eq!(parse_7z_listing(listing).unwrap(), (2, 38));
        assert!(parse_7z_listing("not a listing").is_err());
    }

    #[test]
    fn parses_rar_technical_listings() {
        let listing = r#"
Archive: sample.rar
Details: RAR 5
Name: movie.srt
Type: File
Size: 5712
Packed size: 1168
Name: folder
Type: Directory
Size: 0
"#;
        assert_eq!(parse_rar_listing(listing).unwrap(), (2, 5712));
    }

    #[test]
    fn parses_lsar_json_listings_and_rejects_missing_file_sizes() {
        let listing = br#"{
            "lsarContents": [
                {"XADFileName": "movie.srt", "XADFileSize": 38},
                {"XADFileName": "folder", "XADIsDirectory": true}
            ]
        }"#;
        assert_eq!(parse_lsar_listing(listing).unwrap(), (2, 38));
        let missing_size = br#"{
            "lsarContents": [{"XADFileName": "movie.srt"}]
        }"#;
        assert!(parse_lsar_listing(missing_size).is_err());
    }

    #[test]
    fn archive_discovery_propagates_io_errors() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-directory");
        fs::write(&file, b"x").unwrap();
        let mut subtitles = Vec::new();
        let mut stats = ExtractStats::default();
        assert!(collect_subtitles(&file, &mut subtitles, &mut stats).is_err());
    }

    #[test]
    fn rejects_html_error_page() {
        let dir = tempfile::tempdir().unwrap();
        let err = materialize(b"<!DOCTYPE html><html>blocked</html>", dir.path()).unwrap_err();
        assert!(err.to_string().contains("Unknown archive format"));
    }
}
