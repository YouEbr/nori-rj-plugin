//! Naming rules ported from the user's `rj_download.py`: artist display names,
//! title cleanup and media link priority. Behavior, not code, is the source.

use serde_json::Value;

/// Strip characters a filesystem dislikes (kept for parity with rj_download.py).
#[allow(dead_code)]
pub fn safe(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Title-case a name ONLY when it is entirely lowercase: "sasy" -> "Sasy",
/// "Sasy", "2Pac" and "DJ Mamsi" stay untouched (as `cap` in rj_download.py).
pub fn cap(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || s.chars().any(|c| c.is_uppercase()) {
        return s.to_string();
    }
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The API echoes URL slugs back as artist names ('behnam+bani'); turn '+'
/// into a space and pretty-case the result (as `pretty_artist`).
pub fn pretty_artist(name: &str) -> String {
    let cleaned = name.replace('+', " ");
    cap(&cleaned)
}

/// Strip leading artist segments embedded in titles, up to three repeats,
/// including quotes: 'Hamid Hiraad - "Nimeye Janam"' -> 'Nimeye Janam',
/// 'A - A - Song' (artist A) -> 'Song' (as `clean_title`).
pub fn clean_title(title: &str, artist: &str) -> String {
    let mut t = title.trim().to_string();
    let a = artist.trim();
    if a.is_empty() {
        return t;
    }
    for _ in 0..3 {
        if !t.to_lowercase().starts_with(&a.to_lowercase()) {
            break;
        }
        let rest = &t[a.len()..];
        let rest = rest.trim_start_matches(|c: char| {
            matches!(c, '-' | '–' | '—' | ':' | ' ' | '\t' | '"')
        });
        if rest.is_empty() {
            break;
        }
        t = rest.trim().to_string();
    }
    // Tidy a dangling closing quote from the quoted form.
    if t.ends_with('"') && t.matches('"').count() == 1 {
        t = t.trim_end_matches('"').trim().to_string();
    }
    t
}

/// Best media URL with its quality label: link (mp3-256) > hq_link (aac-256)
/// > lq_link (aac-128) > preview_link (episodes) (as `media_link`).
pub fn media_link(v: &Value) -> Option<(String, &'static str)> {
    for (key, quality) in [
        ("link", "mp3-256"),
        ("hq_link", "aac-256"),
        ("lq_link", "aac-128"),
        ("preview_link", "preview"),
    ] {
        if let Some(url) = v.get(key).and_then(|x| x.as_str()) {
            let url = url.trim();
            if url.starts_with("http") {
                return Some((url.to_string(), quality));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_titles_only_lowercase_names() {
        assert_eq!(cap("sasy"), "Sasy");
        assert_eq!(cap("Sasy"), "Sasy");
        assert_eq!(cap("2Pac"), "2Pac");
        assert_eq!(cap("DJ Mamsi"), "DJ Mamsi");
        // Python's `w[:1].upper()` uppercases only the first letter.
        assert_eq!(cap("dj mamsi"), "Dj Mamsi");
        assert_eq!(cap(""), "");
    }

    #[test]
    fn pretty_artist_unslashes_slugs() {
        assert_eq!(pretty_artist("behnam+bani"), "Behnam Bani");
        assert_eq!(pretty_artist("Sasy"), "Sasy");
        assert_eq!(pretty_artist("sasy"), "Sasy");
    }

    #[test]
    fn clean_title_strips_artist_segments() {
        assert_eq!(clean_title("Sasy - Zakaria", "Sasy"), "Zakaria");
        assert_eq!(
            clean_title("Hamid Hiraad - \"Nimeye Janam\"", "Hamid Hiraad"),
            "Nimeye Janam"
        );
        assert_eq!(clean_title("A - A - Song", "A"), "Song");
        assert_eq!(clean_title("Zakaria", "Sasy"), "Zakaria");
        assert_eq!(clean_title("", "Sasy"), "");
    }

    #[test]
    fn media_link_prefers_best_quality() {
        let v = serde_json::json!({
            "link": "https://h/mp3-256/a.mp3",
            "hq_link": "https://h/aac-256/a.m4a",
            "lq_link": "https://h/aac-128/a.m4a"
        });
        let (url, quality) = media_link(&v).unwrap();
        assert_eq!(quality, "mp3-256");
        assert!(url.ends_with("a.mp3"));

        let v = serde_json::json!({ "lq_link": "https://h/aac-128/a.m4a" });
        let (url, quality) = media_link(&v).unwrap();
        assert_eq!(quality, "aac-128");
        assert!(url.ends_with("a.m4a"));

        let empty = serde_json::json!({});
        assert!(media_link(&empty).is_none());
    }

    #[test]
    fn safe_strips_bad_chars() {
        assert_eq!(safe("A/B:C?"), "ABC");
    }
}
