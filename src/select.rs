//! FPS probing and subtitle ranking (title relevance first, then FPS closeness).

use crate::error::{Error, Result};
use crate::site::{is_year, SubtitleResult};
use std::path::Path;
use std::process::Command;

/// Parse a rational frame rate like "24000/1001"; rejects "0/0" and garbage.
pub fn parse_rate(rate: &str) -> Option<f64> {
    let (num, den) = rate.split_once('/')?;
    let num: f64 = num.trim().parse().ok()?;
    let den: f64 = den.trim().parse().ok()?;
    if !num.is_finite() || !den.is_finite() || num <= 0.0 || den <= 0.0 {
        return None;
    }
    let fps = num / den;
    if fps.is_finite() && fps > 0.0 {
        Some(fps)
    } else {
        None
    }
}

pub fn get_fps(movie_path: &Path) -> Result<f64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_streams"])
        .arg(movie_path)
        .output()
        .map_err(|e| Error::ToolSpawn {
            tool: "ffprobe".into(),
            source: e,
        })?;

    if !output.status.success() {
        return Err(Error::ToolFailed {
            tool: "ffprobe".into(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| Error::msg(format!("Failed to parse ffprobe output: {}", e)))?;

    let streams = json
        .get("streams")
        .and_then(|s| s.as_array())
        .ok_or_else(|| Error::msg("No streams in ffprobe output"))?;

    for stream in streams {
        if stream.get("codec_type").and_then(|t| t.as_str()) != Some("video") {
            continue;
        }
        for field in ["r_frame_rate", "avg_frame_rate"] {
            if let Some(fps) = stream
                .get(field)
                .and_then(|r| r.as_str())
                .and_then(parse_rate)
            {
                return Ok(fps);
            }
        }
    }

    Err(Error::msg("Could not find video stream FPS"))
}

pub fn parse_fps(fps_str: &str) -> Option<f64> {
    let cleaned = fps_str.trim().replace(',', ".");
    let fps: f64 = cleaned.parse().ok()?;
    if fps.is_finite() && fps > 0.0 {
        Some(fps)
    } else {
        None
    }
}

pub fn fps_mismatch(target: Option<f64>, subtitle_fps: &str) -> bool {
    match (target, parse_fps(subtitle_fps)) {
        (Some(target), Some(subtitle)) => (target - subtitle).abs() >= 1.0,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpsMatch {
    Exact,
    Approximate,
    None,
}

impl FpsMatch {
    pub fn label(self) -> &'static str {
        match self {
            FpsMatch::Exact => "exact FPS match",
            FpsMatch::Approximate => "approximate FPS match",
            FpsMatch::None => "no FPS match",
        }
    }
}

const ARTICLES: &[&str] = &["the", "a", "an"];

fn normalize_words(s: &str) -> Vec<String> {
    let mut words: Vec<String> = s
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !ARTICLES.contains(w))
        .map(str::to_string)
        .collect();
    // A trailing year is usually release metadata. Leading and sole numeric
    // words can be part of the title itself ("2001", "1984").
    if words.len() > 1 && words.last().map(|w| is_year(w)).unwrap_or(false) {
        words.pop();
    }
    words
}

/// The site lists sequels as "Matrix Reloaded, The (2003)"; the part before
/// the comma, without parenthesized extras, is the main title.
fn main_title(title: &str) -> String {
    let before_comma = title.split(',').next().unwrap_or(title);
    let mut out = String::new();
    let mut depth = 0u32;
    for c in before_comma.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// 3 = exact main-title match, 2 = one title is a word-prefix of the other,
/// 1 = all query words appear somewhere in the title, 0 = unrelated.
pub fn title_score(query: &str, title: &str) -> u8 {
    let q = normalize_words(query);
    if q.is_empty() {
        return 0;
    }
    let main = normalize_words(&main_title(title));
    if main == q {
        return 3;
    }
    if main.len() >= q.len() && main[..q.len()] == q[..] {
        return 2;
    }
    if !main.is_empty() && q.len() >= main.len() && q[..main.len()] == main[..] {
        return 2;
    }
    let full = normalize_words(title);
    if q.iter().all(|w| full.contains(w)) {
        return 1;
    }
    0
}

/// Rank results by title relevance to the query first, then by FPS closeness
/// to the movie (unknown FPS sorts last). The caller tries them in order so
/// an undownloadable entry does not abort the whole run.
pub fn rank_subtitles<'a>(
    results: &'a [SubtitleResult],
    query: &str,
    target: Option<f64>,
) -> Vec<(&'a SubtitleResult, FpsMatch)> {
    let mut scored: Vec<(u8, f64, &SubtitleResult)> = results
        .iter()
        .filter_map(|r| {
            let score = title_score(query, &r.title);
            if score == 0 {
                return None;
            }
            let diff = match (target, parse_fps(&r.fps)) {
                (Some(t), Some(f)) => (t - f).abs(),
                _ => f64::INFINITY,
            };
            Some((score, diff, r))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    scored
        .into_iter()
        .map(|(_, diff, r)| {
            let kind = if diff < 0.1 {
                FpsMatch::Exact
            } else if diff < 1.0 {
                FpsMatch::Approximate
            } else {
                FpsMatch::None
            };
            (r, kind)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(fps: &str) -> SubtitleResult {
        SubtitleResult {
            title: format!("title-{}", fps),
            fps: fps.to_string(),
            language: "English".to_string(),
            download_link: String::new(),
        }
    }

    #[test]
    fn parses_rational_frame_rates() {
        assert!((parse_rate("24000/1001").unwrap() - 23.976).abs() < 0.001);
        assert_eq!(parse_rate("25/1"), Some(25.0));
        assert_eq!(parse_rate("0/0"), None);
        assert_eq!(parse_rate("garbage"), None);
    }

    #[test]
    fn parses_comma_decimal_fps() {
        assert_eq!(parse_fps("23,976"), Some(23.976));
        assert_eq!(parse_fps("0"), None);
        assert_eq!(parse_fps("n/a"), None);
    }

    #[test]
    fn scores_title_relevance() {
        assert_eq!(title_score("matrix", "Matrix, The (1999)"), 3);
        assert_eq!(title_score("the matrix", "Matrix, The (1999)"), 3);
        assert_eq!(title_score("matrix", "Matrix Reloaded, The (2003)"), 2);
        assert_eq!(title_score("matrix", "Armitage: Dual Matrix (2002) (V)"), 1);
        assert_eq!(title_score("matrix", "Inception (2010)"), 0);
        assert_eq!(title_score("inception 2010", "Inception (2010)"), 3);
    }

    #[test]
    fn ranks_closest_fps_first() {
        let results = vec![result("25"), result("24"), result("23.976")];
        let ranked = rank_subtitles(&results, "title", Some(23.976));
        assert_eq!(ranked[0].0.fps, "23.976");
        assert_eq!(ranked[0].1, FpsMatch::Exact);

        let ranked = rank_subtitles(&results, "title", Some(24.3));
        assert_eq!(ranked[0].0.fps, "24");
        assert_eq!(ranked[0].1, FpsMatch::Approximate);

        let ranked = rank_subtitles(&results, "title", Some(30.0));
        assert_eq!(ranked[0].0.fps, "25");
        assert_eq!(ranked[0].1, FpsMatch::None);

        let ranked = rank_subtitles(&results, "title", None);
        assert_eq!(ranked[0].0.fps, "25");
        assert_eq!(ranked[0].1, FpsMatch::None);
    }

    #[test]
    fn unknown_fps_sorts_last_and_empty_input() {
        let results = vec![result("0"), result("23.976")];
        let ranked = rank_subtitles(&results, "title", Some(23.976));
        assert_eq!(ranked[0].0.fps, "23.976");
        assert_eq!(ranked[0].1, FpsMatch::Exact);
        assert_eq!(ranked[1].0.fps, "0");
        assert!(rank_subtitles(&[], "title", Some(24.0)).is_empty());
    }

    #[test]
    fn prefers_title_relevance_over_fps() {
        let mut wrong_movie = result("23.976");
        wrong_movie.title = "Armitage: Dual Matrix (2002) (V)".to_string();
        let mut right_movie = result("25");
        right_movie.title = "Matrix, The (1999)".to_string();
        let results = vec![wrong_movie, right_movie];
        let ranked = rank_subtitles(&results, "matrix", Some(23.976));
        assert_eq!(ranked[0].0.title, "Matrix, The (1999)");
        assert_eq!(ranked[0].1, FpsMatch::None);
        assert_eq!(ranked[1].0.title, "Armitage: Dual Matrix (2002) (V)");
    }

    #[test]
    fn preserves_numeric_title_words() {
        assert_eq!(title_score("1984", "1984 (1984)"), 3);
        assert_eq!(title_score("2001", "2001 A Space Odyssey (1968)"), 2);
    }

    #[test]
    fn excludes_unrelated_titles() {
        let mut unrelated = result("23.976");
        unrelated.title = "Inception (2010)".to_string();
        let results = vec![unrelated];
        assert!(rank_subtitles(&results, "matrix", Some(23.976)).is_empty());
    }

    #[test]
    fn detects_only_known_fps_mismatches() {
        assert!(fps_mismatch(Some(25.0), "24"));
        assert!(!fps_mismatch(Some(25.0), "24.5"));
        assert!(!fps_mismatch(None, "24"));
        assert!(!fps_mismatch(Some(25.0), "unknown"));
    }

    #[test]
    fn rejects_non_finite_frame_rates() {
        assert_eq!(parse_fps("inf"), None);
        assert_eq!(parse_rate("inf/1"), None);
        assert_eq!(parse_rate("1/inf"), None);
        assert_eq!(parse_rate("1e308/1e-308"), None);
    }
}
