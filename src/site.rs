//! titrari.ro search and download client.

use crate::error::{Error, Result};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

static NUMERIC_ENTITY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#(?:x([0-9A-Fa-f]+)|([0-9]+));").unwrap());

pub const BASE_URL: &str = "https://www.titrari.ro";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
                         AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const PAGE_SIZE: usize = 20;
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;

/// Site language filter values (the `z3` search parameter), with accepted aliases.
const LANGUAGES: &[(&[&str], i32, &str)] = &[
    (&["all", "toate"], -1, "All languages"),
    (&["ro", "romanian", "romana"], 1, "Romanian"),
    (&["en", "english", "engleza"], 2, "English"),
    (&["es", "spanish", "spaniola"], 3, "Spanish"),
    (&["de", "german", "germana"], 4, "German"),
    (&["it", "italian", "italiana"], 5, "Italian"),
    (&["pt", "portuguese", "portugheza"], 6, "Portuguese"),
    (&["fr", "french", "franceza"], 7, "French"),
    (&["cs", "czech", "ceha"], 18, "Czech"),
    (&["ru", "russian", "rusa"], 19, "Russian"),
    (&["hu", "hungarian", "maghiara"], 20, "Hungarian"),
];

pub fn language_z3(input: &str) -> Option<i32> {
    let lower = input.to_lowercase();
    LANGUAGES
        .iter()
        .find(|(codes, _, _)| codes.contains(&lower.as_str()))
        .map(|(_, z3, _)| *z3)
}

pub fn language_name(z3: i32) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(_, value, _)| *value == z3)
        .map(|(_, _, name)| *name)
        .unwrap_or("Unknown")
}

/// `z1` is the result offset (0, 20, 40, ...), `z4=1` sorts by date.
pub fn search_url(movie_name: &str, z3: i32, offset: usize) -> String {
    format!(
        "{}/index.php?page=cautare&z1={}&z2={}&z3={}&z4=1",
        BASE_URL,
        offset,
        urlencoding::encode(movie_name),
        z3
    )
}

#[derive(Debug, Clone)]
pub struct SubtitleResult {
    pub title: String,
    pub fps: String,
    pub language: String,
    pub download_link: String,
}

fn decode_entities(s: &str) -> String {
    let decoded = NUMERIC_ENTITY_RE.replace_all(s, |caps: &regex::Captures<'_>| {
        let code = caps
            .get(1)
            .map(|m| u32::from_str_radix(m.as_str(), 16))
            .or_else(|| caps.get(2).map(|m| m.as_str().parse::<u32>()))
            .and_then(|result| result.ok())
            .and_then(char::from_u32);
        match code {
            Some(c) => c.to_string(),
            None => caps
                .get(0)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
        }
    });
    // &amp; must be decoded last so "&amp;lt;" does not become "<".
    decoded
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Each search result block starts with an `<h1>` title, followed by the
/// language flag, the download link and the framerate, in that order.
pub fn parse_search_results(body: &str) -> Vec<SubtitleResult> {
    let title_re = Regex::new(r"(?is)<h1\b[^>]*>\s*<a\b[^>]*>(.*?)</a>\s*</h1>").unwrap();
    let tag_re = Regex::new(r"(?s)<[^>]+>").unwrap();
    let id_re = Regex::new(r"get\.php\?id=(\d+)").unwrap();
    let fps_re = Regex::new(r"(?is)Framerate:\s*<b\b[^>]*>\s*([\d.,]+)\s*FPS\s*</b>").unwrap();
    let flag_re = Regex::new(r"flags/(\d+)\.gif").unwrap();

    let titles: Vec<(usize, String)> = title_re
        .captures_iter(body)
        .filter_map(|cap| {
            let m = cap.get(0)?;
            let inner = tag_re.replace_all(cap.get(1)?.as_str(), "");
            let decoded = decode_entities(&inner);
            let title = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
            Some((m.start(), title))
        })
        .collect();

    let mut results = Vec::new();
    for (i, (pos, title)) in titles.iter().enumerate() {
        let end = titles.get(i + 1).map(|(p, _)| *p).unwrap_or(body.len());
        let block = &body[*pos..end];

        let Some(id) = id_re.captures(block).and_then(|c| c.get(1)) else {
            continue;
        };
        let fps = fps_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| "0".to_string());
        let language = flag_re
            .captures(block)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<i32>().ok())
            .map(language_name)
            .unwrap_or("Unknown")
            .to_string();

        results.push(SubtitleResult {
            title: title.clone(),
            fps,
            language,
            download_link: format!("{}/get.php?id={}", BASE_URL, id.as_str()),
        });
    }
    results
}

/// Total hit count from the "1-20/30370" pager label, if present.
pub fn parse_total(body: &str) -> Option<usize> {
    let re = Regex::new(r"\d+-\d+/(\d+)").unwrap();
    re.captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse().ok())
}

pub fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .cookie_store(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()?)
}

/// Visit the homepage once so the cookie jar holds the session.
pub fn warm_session(client: &reqwest::blocking::Client) -> Result<()> {
    client.get(BASE_URL).send()?.error_for_status()?;
    Ok(())
}

fn fetch_page(client: &reqwest::blocking::Client, url: &str) -> Result<String> {
    let response = client.get(url).send()?.error_for_status()?;
    let bytes = crate::io::read_limited(response, MAX_PAGE_BYTES)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Fetch up to `pages` result pages, following the `z1` offset pager.
pub fn search(
    client: &reqwest::blocking::Client,
    movie_name: &str,
    z3: i32,
    pages: usize,
) -> Result<Vec<SubtitleResult>> {
    let mut results: Vec<SubtitleResult> = Vec::new();
    for page in 0..pages.max(1) {
        let url = search_url(movie_name, z3, page * PAGE_SIZE);
        if page == 0 {
            println!("Search URL: {}", url);
        }
        let body = fetch_page(client, &url)?;
        let page_results = parse_search_results(&body);
        let total = parse_total(&body);
        let got = page_results.len();

        for r in page_results {
            if !results.iter().any(|x| x.download_link == r.download_link) {
                results.push(r);
            }
        }

        let exhausted = match total {
            Some(t) => results.len() >= t,
            None => got < PAGE_SIZE,
        };
        if got < PAGE_SIZE || exhausted {
            break;
        }
    }
    Ok(results)
}

const SCENE_TAGS: &[&str] = &[
    "1080p",
    "720p",
    "2160p",
    "4k",
    "8k",
    "bluray",
    "bdrip",
    "brrip",
    "webrip",
    "webdl",
    "hdtv",
    "dvdrip",
    "dvdscr",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "remux",
    "proper",
    "repack",
    "10bit",
    "hdr",
    "remastered",
];

pub(crate) fn is_year(token: &str) -> bool {
    token.len() == 4
        && token.bytes().all(|b| b.is_ascii_digit())
        && (1900..=2099).contains(&token.parse::<u32>().unwrap_or(0))
}

fn is_scene_tag(token: &str) -> bool {
    let lower = token.to_lowercase();
    SCENE_TAGS.contains(&lower.as_str())
        || lower == "web-dl"
        || ["x264-", "x265-", "h264-", "h265-"]
            .iter()
            .any(|p| lower.starts_with(p))
}

/// Strip scene-release noise while preserving numeric title words:
/// "The.Matrix.1999.1080p.BluRay.x264-GRP" -> "The Matrix 1999".
/// `query_variants` supplies progressively year-free alternatives.
pub fn clean_query(raw: &str) -> String {
    let replaced = raw.replace(['.', '_'], " ");
    let tokens: Vec<&str> = replaced.split_whitespace().collect();
    let mut end = tokens.len();
    for (i, token) in tokens.iter().enumerate() {
        if i > 0 && is_scene_tag(token) {
            end = i;
            break;
        }
    }
    tokens[..end].join(" ")
}

/// Derive a search name from a movie filename.
pub fn name_from_file(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    clean_query(&stem)
}

pub struct SearchOutcome {
    pub results: Vec<SubtitleResult>,
    pub query: String,
    /// The language filter that actually produced the results (-1 after fallback).
    pub z3_used: i32,
    /// True when no results existed in the requested language and mixed-language
    /// results from the all-languages search are being returned instead.
    pub mixed_languages: bool,
}

fn strip_trailing_year(value: &str) -> Option<String> {
    let mut words: Vec<&str> = value.split_whitespace().collect();
    if words.len() > 1 && words.last().map(|w| is_year(w)).unwrap_or(false) {
        words.pop();
        Some(words.join(" "))
    } else {
        None
    }
}

fn push_unique(variants: &mut Vec<String>, value: String) {
    if !variants.contains(&value) {
        variants.push(value);
    }
}

/// Try specific numeric-preserving names first, then progressively remove
/// trailing release years and leading articles. Raw input and a shortened
/// prefix remain fallbacks for unusual filenames.
pub fn query_variants(name: &str) -> Vec<String> {
    let cleaned = clean_query(name);
    let mut bases = vec![cleaned.clone()];
    loop {
        let Some(shorter) = bases.last().and_then(|base| strip_trailing_year(base)) else {
            break;
        };
        bases.push(shorter);
    }

    let mut variants = Vec::new();
    for base in &bases {
        push_unique(&mut variants, base.clone());
        let mut words = base.split_whitespace();
        if let Some(first) = words.next() {
            if ["the", "a", "an"].contains(&first.to_lowercase().as_str()) {
                let rest: Vec<&str> = words.collect();
                if !rest.is_empty() {
                    push_unique(&mut variants, rest.join(" "));
                }
            }
        }
    }

    let raw = name.trim();
    if raw != cleaned {
        push_unique(&mut variants, raw.to_string());
    }
    if let Some(broadest) = bases.last() {
        let words: Vec<&str> = broadest.split_whitespace().collect();
        if words.len() > 3 {
            push_unique(&mut variants, words[..3].join(" "));
        }
    }
    variants
}

/// Search with query variants, then fall back to the all-languages filter
/// when the requested language has no hits.
pub fn search_smart(
    client: &reqwest::blocking::Client,
    name: &str,
    z3: i32,
    pages: usize,
) -> Result<SearchOutcome> {
    search_smart_with(name, z3, pages, |query, language, pages| {
        search(client, query, language, pages)
    })
}

fn search_smart_with<F>(name: &str, z3: i32, pages: usize, mut search: F) -> Result<SearchOutcome>
where
    F: FnMut(&str, i32, usize) -> Result<Vec<SubtitleResult>>,
{
    let queries = query_variants(name);
    let cleaned = &queries[0];

    for query in &queries {
        let results = search(query, z3, pages)?;
        if !results.is_empty() {
            return Ok(SearchOutcome {
                results,
                query: query.clone(),
                z3_used: z3,
                mixed_languages: false,
            });
        }
        if queries.len() > 1 {
            eprintln!("No results for '{}', trying next query variant...", query);
        }
    }

    if z3 != -1 {
        eprintln!(
            "No {} results for '{}'; searching all languages...",
            language_name(z3),
            cleaned
        );
        for query in &queries {
            let results = search(query, -1, pages)?;
            if results.is_empty() {
                continue;
            }

            let wanted = language_name(z3);
            if results.iter().any(|r| r.language == wanted) {
                let matching: Vec<SubtitleResult> = results
                    .into_iter()
                    .filter(|r| r.language == wanted)
                    .collect();
                return Ok(SearchOutcome {
                    results: matching,
                    query: query.clone(),
                    z3_used: -1,
                    mixed_languages: false,
                });
            }
            return Ok(SearchOutcome {
                results,
                query: query.clone(),
                z3_used: -1,
                mixed_languages: true,
            });
        }
    }

    Err(Error::NoResults(name.to_string()))
}

/// Download with the shared session client (cookies, UA) and browser-like headers.
pub fn download(client: &reqwest::blocking::Client, url: &str, referer: &str) -> Result<Vec<u8>> {
    println!("Downloading from: {}", url);
    let response = client
        .get(url)
        .timeout(Duration::from_secs(120))
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.5")
        .header("Referer", referer)
        .send()?
        .error_for_status()?;
    crate::io::read_limited(response, MAX_DOWNLOAD_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_language_aliases() {
        assert_eq!(language_z3("en"), Some(2));
        assert_eq!(language_z3("English"), Some(2));
        assert_eq!(language_z3("ro"), Some(1));
        assert_eq!(language_z3("all"), Some(-1));
        assert_eq!(language_z3("xx"), None);
        assert_eq!(language_name(2), "English");
    }

    #[test]
    fn decodes_html_entities() {
        assert_eq!(decode_entities("A &amp; B &#39;C&#39;"), "A & B 'C'");
        assert_eq!(decode_entities("&amp;lt;"), "&lt;");
    }

    #[test]
    fn builds_offset_search_urls() {
        assert_eq!(
            search_url("the matrix", 2, 20),
            "https://www.titrari.ro/index.php?page=cautare&z1=20&z2=the%20matrix&z3=2&z4=1"
        );
    }

    #[test]
    fn parses_result_blocks_with_correct_pairing() {
        let body = r#"
            <h1><a style=color:black href=index.php?page=cautamainaltaparte&z8=1&z5=111>Movie A (2010)</a></h1>
            [ Romana ]<br><img src=https://www.titrari.ro/flags/1.gif>
            <a href=get.php?id=111><font color=red>Descarca</font></a>
            Framerate: <b>23.97 FPS</b><br>Numar de discuri: <b>1 cd</b>
            <h1><a style=color:black href=index.php?page=cautamainaltaparte&z8=1&z5=222>Movie B &amp; More</a></h1>
            [ Engleza ]<br><img src=https://www.titrari.ro/flags/2.gif>
            <a href=get.php?id=222><font color=red>Descarca</font></a>
            Framerate: <b>25 FPS</b>
        "#;
        let results = parse_search_results(body);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title, "Movie A (2010)");
        assert_eq!(results[0].fps, "23.97");
        assert_eq!(results[0].language, "Romanian");
        assert_eq!(
            results[0].download_link,
            "https://www.titrari.ro/get.php?id=111"
        );
        assert_eq!(results[1].title, "Movie B & More");
        assert_eq!(results[1].fps, "25");
        assert_eq!(results[1].language, "English");
        assert_eq!(
            results[1].download_link,
            "https://www.titrari.ro/get.php?id=222"
        );
    }

    #[test]
    fn parses_markup_variants() {
        let body = r#"
            <h1 class="result">
              <a href="index.php?page=movie">Movie <span>&#65;</span> &amp; More</a>
            </h1>
            <img src="flags/2.gif">
            <a href="get.php?id=42">Download</a>
            Framerate: <b class="fps">25 FPS</b>
        "#;
        let results = parse_search_results(body);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Movie A & More");
        assert_eq!(results[0].fps, "25");
        assert_eq!(results[0].language, "English");
        assert_eq!(
            results[0].download_link,
            "https://www.titrari.ro/get.php?id=42"
        );
    }

    #[test]
    fn parses_real_inception_page() {
        let body = include_str!("../tests/fixtures/search_inception_ro.html");
        let results = parse_search_results(body);
        assert_eq!(results.len(), 10);
        assert_eq!(results[0].title, "Inception (2010)");
        assert_eq!(results[0].fps, "23.97");
        assert_eq!(
            results[0].download_link,
            "https://www.titrari.ro/get.php?id=135383"
        );
        assert!(results.iter().all(|r| r.language == "Romanian"));
        assert_eq!(parse_total(body), Some(10));
    }

    #[test]
    fn parses_real_matrix_english_page() {
        let body = include_str!("../tests/fixtures/search_matrix_en.html");
        let results = parse_search_results(body);
        assert_eq!(results.len(), 5);
        assert_eq!(results[0].title, "Armitage: Dual Matrix (2002) (V)");
        assert_eq!(results[4].title, "Matrix, The (1999)");
        assert_eq!(results[4].fps, "25");
        assert!(results.iter().all(|r| r.language == "English"));
        assert_eq!(parse_total(body), Some(5));
    }

    #[test]
    fn parses_pager_total() {
        assert_eq!(
            parse_total("<td class=row1 align=center>1-20/30370</td>"),
            Some(30370)
        );
        assert_eq!(parse_total("no pager here"), None);
    }

    #[test]
    fn cleans_scene_release_names() {
        assert_eq!(
            clean_query("The.Matrix.1999.1080p.BluRay.x264-GROUP"),
            "The Matrix 1999"
        );
        assert_eq!(clean_query("Inception_2010_WEBRip"), "Inception 2010");
        assert_eq!(clean_query("The Matrix"), "The Matrix");
        assert_eq!(
            clean_query("2001.A.Space.Odyssey.1968.1080p"),
            "2001 A Space Odyssey 1968"
        );
        assert_eq!(
            clean_query("Spider-Man.No.Way.Home.2021.2160p.WEB-DL"),
            "Spider-Man No Way Home 2021"
        );
        assert_eq!(
            clean_query("Movie.Name.Without.Year.1080p"),
            "Movie Name Without Year"
        );
        assert_eq!(
            clean_query("Blade.Runner.2049.2017.1080p.BluRay"),
            "Blade Runner 2049 2017"
        );
    }

    #[test]
    fn builds_query_variants_in_order() {
        assert_eq!(query_variants("matrix"), vec!["matrix"]);
        let v = query_variants("The.Matrix.1999.1080p.BluRay");
        assert_eq!(v[0], "The Matrix 1999");
        assert!(v.contains(&"Matrix 1999".to_string()));
        assert!(v.contains(&"The Matrix".to_string()));
        assert!(v.contains(&"Matrix".to_string()));
        assert!(v.contains(&"The.Matrix.1999.1080p.BluRay".to_string()));
        let v = query_variants("The Lord of the Rings 2001");
        assert_eq!(v[0], "The Lord of the Rings 2001");
        assert!(v.contains(&"The Lord of the Rings".to_string()));
        assert!(v.contains(&"Lord of the Rings 2001".to_string()));
        assert!(v.contains(&"The Lord of".to_string()));
        let v = query_variants("Blade.Runner.2049.2017.1080p.BluRay");
        assert_eq!(v[0], "Blade Runner 2049 2017");
        assert_eq!(v[1], "Blade Runner 2049");
        assert_eq!(v[2], "Blade Runner");
    }

    #[test]
    fn all_language_fallback_tries_later_query_variants() {
        let name = "Super.Troopers.2.2018.2160p.WEB-DL";
        let mut calls = Vec::new();
        let outcome = search_smart_with(name, 2, 1, |query, language, _| {
            calls.push((query.to_string(), language));
            if language == -1 && query == "Super Troopers 2" {
                return Ok(vec![SubtitleResult {
                    title: "Super Troopers 2 (2018)".to_string(),
                    fps: "23.97".to_string(),
                    language: "Romanian".to_string(),
                    download_link: "https://www.titrari.ro/get.php?id=1".to_string(),
                }]);
            }
            Ok(Vec::new())
        })
        .unwrap();

        assert_eq!(outcome.query, "Super Troopers 2");
        assert_eq!(outcome.z3_used, -1);
        assert!(outcome.mixed_languages);
        assert_eq!(outcome.results.len(), 1);
        assert_eq!(
            calls,
            [
                ("Super Troopers 2 2018".to_string(), 2),
                ("Super Troopers 2".to_string(), 2),
                (name.to_string(), 2),
                ("Super Troopers 2 2018".to_string(), -1),
                ("Super Troopers 2".to_string(), -1),
            ]
        );
    }

    #[test]
    fn all_language_fallback_exhausts_every_variant_before_failing() {
        let name = "Super.Troopers.2.2018.2160p.WEB-DL";
        let mut calls = Vec::new();
        let result = search_smart_with(name, 2, 1, |query, language, _| {
            calls.push((query.to_string(), language));
            Ok(Vec::new())
        });

        assert!(matches!(result, Err(Error::NoResults(_))));
        assert_eq!(calls.len(), 6);
        assert_eq!(calls[3], ("Super Troopers 2 2018".to_string(), -1));
        assert_eq!(calls[4], ("Super Troopers 2".to_string(), -1));
        assert_eq!(calls[5], (name.to_string(), -1));
    }

    #[test]
    fn derives_name_from_filename() {
        assert_eq!(
            name_from_file(Path::new("/movies/The.Matrix.1999.1080p.BluRay.mkv")),
            "The Matrix 1999"
        );
        assert_eq!(name_from_file(Path::new("Inception.mkv")), "Inception");
    }
}
