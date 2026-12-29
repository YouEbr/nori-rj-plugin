//! Podcasts as albums: shows, episodes, artwork and permlinks.
//!
//! The provider interface has no podcast read, and RJ exposes no bulk episode
//! list (its show pages keep a rolling window), so each show becomes an
//! **album** of its episodes. Album ids `show-<permlink>` resolve through the
//! show resolution; episodes are songs grouped under their show album.

use std::collections::HashSet;

use nori_plugin_sdk::types::Album;
use serde_json::Value;

use crate::naming;
use crate::util::created_at;

/// Playlist ids of podcast episodes carry this prefix.
pub(crate) const PODCAST_PREFIX: &str = "podcast-";

/// A show album record from a search `shows` or `podcasts` entry: one
/// album per show, never one per episode. The album id uses the
/// `show-` prefix so the album page handler resolves it.
///
/// For show entries (`type: "show"`), the name comes from `show_title` or
/// is derived from `permlink`. For episode entries (`type: "podcast"`),
/// the name is derived from `show_permlink` — never from the episode's
/// own `title`, which would name the album after the episode.
pub(crate) fn show_album(entry: &Value) -> Option<Album> {
    let is_episode = entry.get("type").and_then(|t| t.as_str()) == Some("podcast");
    let permlink = if is_episode {
        entry
            .get("show_permlink")
            .and_then(|s| s.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())?
            .to_string()
    } else {
        entry
            .get("permlink")
            .or_else(|| entry.get("show_permlink"))
            .and_then(|s| s.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())?
            .to_string()
    };
    let name = if is_episode {
        // Episode entries: derive the show name from show_permlink.
        naming::cap(&permlink.replace('-', " "))
    } else {
        entry
            .get("show_title")
            .or_else(|| entry.get("name"))
            .and_then(|s| s.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| naming::cap(&permlink.replace('-', " ")))
    };
    let owner = entry
        .get("podcast_artist")
        .and_then(|s| s.as_str())
        .map(|s| naming::pretty_artist(s.trim()))
        .filter(|s| !s.is_empty());
    let cover = entry
        .get("photo_large")
        .or_else(|| entry.get("photo"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    Some(Album {
        id: format!("{}{permlink}", naming::SHOW_ALBUM_PREFIX),
        name,
        artist: owner.clone().unwrap_or_default(),
        artist_id: owner,
        cover,
        song_count: 0,
        duration: 0,
        year: 0,
        released: None,
        kind: None,
        genre: None,
        starred: false,
        external: false,
    })
}

/// Artwork and owner from the newest resolved episode, for show records that
/// carry none of their own (the synthetic fallback path).
pub(crate) fn episode_artwork(resolved: &[Value]) -> (Option<String>, Option<String>) {
    let Some(first) = resolved.first() else {
        return (None, None);
    };
    let cover = first
        .get("photo_large")
        .or_else(|| first.get("photo"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let owner = first
        .get("podcast_artist")
        .and_then(|s| s.as_str())
        .map(|s| naming::pretty_artist(s.trim()))
        .filter(|s| !s.is_empty());
    (cover, owner)
}

/// The newest episode's title among `entries`: episode-shaped entries carry
/// `type`, `title` and `created_at`; show entries carry neither title-bearing
/// episode fields, so they never win.
pub(crate) fn newest_episode_name(entries: &[Value]) -> Option<String> {
    entries
        .iter()
        .filter(|e| e.get("type").and_then(|t| t.as_str()) == Some("podcast"))
        .filter(|e| e.get("created_at").is_some())
        .max_by(|a, b| created_at(a).cmp(created_at(b)))
        .and_then(|e| e.get("title").and_then(|s| s.as_str()))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// One album per unique show_permlink in `entries`, skipping shows `seen`
/// already holds, capped by the caller. Shows are albums in Nori's
/// vocabulary: the album id uses the `show-` prefix so the album page
/// handler resolves it.
pub(crate) fn collect_show_albums(
    entries: Option<&Value>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Album>,
) {
    let Some(arr) = entries.and_then(|a| a.as_array()) else {
        return;
    };
    for entry in arr {
        if let Some(show) = show_album(entry) {
            if seen.insert(show.id.clone()) {
                out.push(show);
            }
        }
    }
}

/// Episode permlinks on a show page: "/podcast/<permlink>-<digits>", in
/// order, deduped, capped at 30 (the rolling window). As rj_download.py.
pub(crate) fn episode_permlinks(html: &str, permlink: &str) -> Vec<String> {
    let html = html.replace("\\/", "/");
    let needle = format!("/podcast/{permlink}-");
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find(&needle) {
        let start = from + at + needle.len();
        let digits = html[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits > 0 {
            let tail: String = html[start..start + digits].to_string();
            let full = format!("{permlink}-{tail}");
            if seen.insert(full.clone()) {
                out.push(full);
            }
            from = start + digits;
        } else {
            from = start;
        }
        if out.len() >= 30 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_cards_name_the_newest_episode() {
        let entries = vec![
            serde_json::json!({
                "type": "show", "show_permlink": "Abo-Atash",
                "show_title": "Abo Atash", "permlink": "Abo-Atash",
            }),
            serde_json::json!({
                "type": "podcast", "show_permlink": "Abo-Atash",
                "title": "Abo Atash 126", "created_at": "2024-01-05",
            }),
            serde_json::json!({
                "type": "podcast", "show_permlink": "Abo-Atash",
                "title": "Abo Atash 127", "created_at": "2024-07-29",
            }),
        ];
        assert_eq!(
            newest_episode_name(&entries).as_deref(),
            Some("Abo Atash 127")
        );
    }

    #[test]
    fn show_entries_alone_have_no_episode_name() {
        let entries = vec![serde_json::json!({
            "type": "show", "show_title": "Abo Atash", "permlink": "Abo-Atash",
        })];
        assert_eq!(newest_episode_name(&entries), None);
    }

    #[test]
    fn episode_artwork_comes_from_the_newest_episode() {
        let resolved = vec![serde_json::json!({
            "photo_large": "https://assets.rjassets.com/x.jpg",
            "podcast_artist": "DJ Taba",
        })];
        let (cover, owner) = episode_artwork(&resolved);
        assert_eq!(cover.as_deref(), Some("https://assets.rjassets.com/x.jpg"));
        assert_eq!(owner.as_deref(), Some("DJ Taba"));
        let (none, none2) = episode_artwork(&[]);
        assert!(none.is_none() && none2.is_none());
    }

    #[test]
    fn permlinks_come_off_the_show_page() {
        let html = r#"{"a":"\/podcast\/abo-atash-127","b":"/podcast/abo-atash-126","c":"/podcast/abo-atash-127","d":"/podcast/abo-atash-abc"}"#;
        let permlinks = episode_permlinks(html, "abo-atash");
        assert_eq!(
            permlinks,
            vec!["abo-atash-127".to_string(), "abo-atash-126".to_string()]
        );
    }

    #[test]
    fn shows_group_into_one_album_each() {
        let entries = serde_json::json!([
            { "type": "show", "id": 4449, "permlink": "Abo-Atash", "show_title": "Abo Atash", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4450, "show_permlink": "Abo-Atash", "title": "Abo Atash 126", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4451, "show_permlink": "Abo-Atash", "title": "Abo Atash 125", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4460, "show_permlink": "Other", "title": "Other 1", "podcast_artist": "Someone" }
        ]);
        let mut seen = HashSet::new();
        let mut shows = Vec::new();
        collect_show_albums(Some(&entries), &mut seen, &mut shows);
        assert_eq!(shows.len(), 2);
        assert_eq!(shows[0].id, "show-Abo-Atash");
        assert_eq!(shows[0].name, "Abo Atash");
        assert_eq!(shows[0].artist, "DJ Taba");
        // A second pass adds nothing: the same shows arrive twice in search.
        collect_show_albums(Some(&entries), &mut seen, &mut shows);
        assert_eq!(shows.len(), 2);
    }
}
