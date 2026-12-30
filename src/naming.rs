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

/// Prefix of album ids that stand for podcast shows: episodes group under
/// their show (wire::episode), and the provider opens the show as an album.
pub const SHOW_ALBUM_PREFIX: &str = "show-";

/// Album ids read from RJ's My Music library. The part after the prefix is
/// RJ's album item id; `album=1` resolves that id to its track list.
pub const LIBRARY_ALBUM_PREFIX: &str = "library-album-";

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
        let rest = rest.trim_start_matches(['-', '–', '—', ':', ' ', '\t', '"']);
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

/// Persian letters to Latin, a small fixed table. Characters outside the
/// table pass through unchanged; `slug` drops what stays non-ASCII.
const TRANSLITERATE: [(char, &str); 38] = [
    ('آ', "a"),
    ('أ', "a"),
    ('ا', "a"),
    ('ب', "b"),
    ('پ', "p"),
    ('ت', "t"),
    ('ث', "s"),
    ('ج', "j"),
    ('چ', "ch"),
    ('ح', "h"),
    ('خ', "kh"),
    ('د', "d"),
    ('ذ', "z"),
    ('ر', "r"),
    ('ز', "z"),
    ('ژ', "zh"),
    ('س', "s"),
    ('ش', "sh"),
    ('ص', "s"),
    ('ض', "z"),
    ('ط', "t"),
    ('ظ', "z"),
    ('ع', "a"),
    ('غ', "gh"),
    ('ف', "f"),
    ('ق', "gh"),
    ('ک', "k"),
    ('ك', "k"),
    ('گ', "g"),
    ('ل', "l"),
    ('م', "m"),
    ('ن', "n"),
    ('ه', "h"),
    ('و', "v"),
    ('ی', "y"),
    ('ي', "y"),
    ('ۍ', "y"),
    ('ة', "h"),
];

/// Map Persian letters to Latin; ASCII passes through as it is; anything
/// else is dropped here (and `slug` drops it too).
pub fn transliterate(s: &str) -> String {
    s.chars()
        .map(|c| {
            if let Some((_, to)) = TRANSLITERATE.iter().find(|(from, _)| *from == c) {
                (*to).to_string()
            } else if c.is_ascii() {
                c.to_string()
            } else {
                String::new()
            }
        })
        .collect()
}

/// Podcast episode ids live in their own RJ namespace: `mp3?id=<n>` and
/// `podcast?id=<n>` answer different records for the same number, so episode
/// record ids carry this prefix and stay apart from colliding song ids.
pub const POD_PREFIX: &str = "pod-";

/// Whether a record id is a podcast episode.
pub fn is_pod(composite: &str) -> bool {
    composite.starts_with(POD_PREFIX)
}

/// The numeric RJ id inside a composite record id: the part before the
/// first '-', past an optional episode prefix. Without one, the whole
/// string is the id.
pub fn rj_id(composite: &str) -> &str {
    let bare = composite.strip_prefix(POD_PREFIX).unwrap_or(composite);
    match bare.find('-') {
        Some(i) => &bare[..i],
        None => bare,
    }
}

/// An ASCII-safe slug of "artist - title": letters and digits kept, '-' and
/// '_' passed through, every other run collapsed to a single '-', trimmed,
/// capped at 70 characters. Persian arrives already transliterated.
pub fn slug(artist: &str, title: &str) -> String {
    // Joined with a space: the separator's own dash would triple up once the
    // spaces around it collapse into dashes.
    let joined = transliterate(&format!("{} {}", artist.trim(), title.trim()));
    let mut out = String::new();
    let mut dash = false;
    for c in joined.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
            dash = !c.is_ascii_alphanumeric();
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let capped: String = trimmed.chars().take(70).collect();
    capped.trim_matches('-').to_string()
}

/// The record id of a song: its RJ id with a readable slug behind it
/// ("160883-Sami-Beigi-To-Baladi-Mano"), so saved download names stay
/// human-readable. Without a slug, the plain numeric id.
pub fn record_id(numeric: &str, artist: &str, title: &str) -> String {
    let s = slug(artist, title);
    if s.is_empty() {
        numeric.to_string()
    } else {
        format!("{numeric}-{s}")
    }
}

/// The record id of a podcast episode: the episode prefix over `record_id`,
/// so the id is readable and its namespace stays distinct from songs.
pub fn pod_record_id(numeric: &str, artist: &str, title: &str) -> String {
    format!("{POD_PREFIX}{}", record_id(numeric, artist, title))
}

/// The id segment of an RJ site url, as radiojavanapi's `url_to_id` does:
/// the last path segment of allowed characters. Without one, None.
///
/// Kept as a public helper for parity with radiojavanapi and covered by tests;
/// the cdylib build does not call it, hence the allow.
#[allow(dead_code)]
pub fn url_to_id(url: &str) -> Option<String> {
    // The id lives in the path, after the scheme and host: a bare host url
    // carries none.
    let after_scheme = url.find("://")? + 3;
    let path_start = url[after_scheme..].find('/')? + after_scheme;
    let segment = url[path_start..]
        .rsplit('/')
        .find(|s| !s.is_empty())?
        .to_string();
    let ok = segment
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '(' | ')' | '+' | '.'));
    ok.then_some(segment)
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

/// Premium-wall candidates derived from a preview url, best first, as the
/// bypass in `rj_download.py`: premium episodes carry no link fields, but the
/// full quality tiers sit at the same path with only the folder swapped —
/// `.../preview/5501-x.mp3` becomes `.../mp3-256/5501-x.mp3`,
/// `.../aac-256/5501-x.m4a`, `.../aac-128/5501-x.m4a`. The file stem is kept;
/// the extension follows the tier. Empty when the url is not a preview path.
pub fn premium_candidates(preview: &str) -> Vec<(String, &'static str)> {
    if !preview.contains("/preview/") {
        return Vec::new();
    }
    let stem = preview
        .rsplit_once('.')
        .map(|(base, _)| base)
        .unwrap_or(preview);
    [
        ("mp3-256", ".mp3"),
        ("aac-256", ".m4a"),
        ("aac-128", ".m4a"),
    ]
    .iter()
    .map(|&(tier, ext)| {
        let url = stem.replace("/preview/", &format!("/{tier}/"));
        (format!("{url}{ext}"), tier)
    })
    .collect()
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
    fn premium_candidates_derive_the_tier_paths() {
        let preview =
            "https://host2.rjmedia-content.app/media/podcast/preview/5501-1d160e49181a052.mp3";
        let candidates = premium_candidates(preview);
        assert_eq!(candidates.len(), 3);
        assert_eq!(
            candidates[0].0,
            "https://host2.rjmedia-content.app/media/podcast/mp3-256/5501-1d160e49181a052.mp3"
        );
        assert_eq!(candidates[0].1, "mp3-256");
        assert_eq!(
            candidates[1].0,
            "https://host2.rjmedia-content.app/media/podcast/aac-256/5501-1d160e49181a052.m4a"
        );
        assert_eq!(candidates[1].1, "aac-256");
        assert_eq!(
            candidates[2].0,
            "https://host2.rjmedia-content.app/media/podcast/aac-128/5501-1d160e49181a052.m4a"
        );
        assert_eq!(candidates[2].1, "aac-128");
        // A song url carries no preview folder: nothing derives.
        assert!(
            premium_candidates("https://host1.rjmedia-content.app/media/mp3/7301-abc.mp3")
                .is_empty()
        );
    }

    #[test]
    fn safe_strips_bad_chars() {
        assert_eq!(safe("A/B:C?"), "ABC");
    }

    #[test]
    fn transliterate_maps_persian_letters() {
        assert_eq!(transliterate("پ"), "p");
        assert_eq!(transliterate("چ"), "ch");
        assert_eq!(transliterate("ژ"), "zh");
        assert_eq!(transliterate("گ"), "g");
        assert_eq!(transliterate("ک"), "k");
        assert_eq!(transliterate("ی"), "y");
        // ASCII passes through untouched.
        assert_eq!(transliterate("Abc 123"), "Abc 123");
    }

    #[test]
    fn rj_id_splits_composite_ids() {
        assert_eq!(rj_id("160883-Sami-Beigi-To-Baladi-Mano"), "160883");
        assert_eq!(rj_id("160883"), "160883");
        assert_eq!(rj_id("5576-DJ-Taba-Abo-Atash-127"), "5576");
        // Episode ids carry the pod prefix over their numeric id.
        assert_eq!(rj_id("pod-3197-Hezaro-Yek-Shab-183"), "3197");
        assert!(is_pod("pod-3197-Hezaro-Yek-Shab-183"));
        assert!(!is_pod("160883-Sami-Beigi-To-Baladi-Mano"));
    }

    #[test]
    fn pod_record_id_carries_the_prefix() {
        let id = pod_record_id("3197", "DJ Delbar", "Hezaro Yek Shab 183");
        assert_eq!(id, "pod-3197-DJ-Delbar-Hezaro-Yek-Shab-183");
        assert_eq!(rj_id(&id), "3197");
    }

    #[test]
    fn slug_is_ascii_and_capped() {
        assert_eq!(
            slug("Sami Beigi", "To Baladi Mano"),
            "Sami-Beigi-To-Baladi-Mano"
        );
        // Persian arrives transliterated, spaces collapse to single dashes.
        assert_eq!(
            slug("DJ   Taba", "Abo  Atash   127"),
            "DJ-Taba-Abo-Atash-127"
        );
        // Non-ASCII leftovers are dropped, runs collapse.
        assert_eq!(slug("Sasy", "Zakaria!@#"), "Sasy-Zakaria");
        let long = slug("A", &"x".repeat(200));
        assert_eq!(long.len(), 70);
    }

    #[test]
    fn record_id_carries_numeric_prefix() {
        assert_eq!(
            record_id("160883", "Sami Beigi", "To Baladi Mano"),
            "160883-Sami-Beigi-To-Baladi-Mano"
        );
        // Without a slug the plain numeric id stays.
        assert_eq!(record_id("160883", "", ""), "160883");
        assert_eq!(
            rj_id(&record_id("5576", "DJ Taba", "Abo Atash 127")),
            "5576"
        );
    }

    #[test]
    fn url_to_id_takes_the_last_segment() {
        assert_eq!(
            url_to_id("https://play.radiojavan.com/podcast/abo-atash-127").as_deref(),
            Some("abo-atash-127")
        );
        assert_eq!(
            url_to_id("https://play.radiojavan.com/song/sijal-baz-mirim-baham").as_deref(),
            Some("sijal-baz-mirim-baham")
        );
        assert_eq!(url_to_id("https://play.radiojavan.com/"), None);
    }
}
