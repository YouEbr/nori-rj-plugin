//! Podcasts as playlists: shows, episodes, artwork and permlinks.
//!
//! The provider interface has no podcast read, and RJ exposes no bulk episode
//! list (its show pages keep a rolling window), so each show becomes a
//! **playlist** of its episodes. Playlist ids `podcast-<episode-id>` resolve
//! through the podcast endpoint; `podcast-show-<permlink>` is a show.
//! Playlists support progressive loading via `parts::show_playlist`, which
//! lets nori show the initial window immediately and append older episodes
//! as they are probed.

use std::collections::HashSet;

use nori_plugin_sdk::types::Playlist;
use serde_json::Value;

use crate::naming;

/// Playlist ids of podcast episodes carry this prefix.
pub(crate) const PODCAST_PREFIX: &str = "podcast-";

/// Playlist ids of podcast shows carry this prefix; the part behind it is
/// the show's permlink.
pub(crate) const SHOW_PREFIX: &str = "podcast-show-";

/// Whether a podcast entry is an episode rather than a show record.
///
/// RJ uses `type: "podcast"` for both. Show records carry the show permlink
/// in both `permlink` and `show_permlink` (and usually a `show_title`), while
/// episode records have an episode permlink and a separate `show_permlink`.
pub(crate) fn is_episode(entry: &Value) -> bool {
    if entry.get("type").and_then(|t| t.as_str()) != Some("podcast") {
        return false;
    }

    let field = |key: &str| {
        entry
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let permlink = field("permlink");
    let show_permlink = field("show_permlink");
    let show_title = field("show_title");
    let title = field("title").or_else(|| field("name"));

    let has_permlink = permlink.is_some();
    let has_show_permlink = show_permlink.is_some();
    let same_slug = match (permlink, show_permlink) {
        (Some(permlink), Some(show_permlink)) => permlink.eq_ignore_ascii_case(show_permlink),
        _ => false,
    };
    if same_slug {
        return false;
    }
    if let (Some(show_title), Some(title)) = (show_title, title) {
        if title.eq_ignore_ascii_case(show_title) {
            return false;
        }
    }

    // A record needs at least one permlink and an episode title. Show
    // records are filtered above by their matching slugs or show title.
    if !has_permlink && !has_show_permlink {
        return false;
    }
    title.is_some()
}

/// A show playlist record from a search `shows` or `podcasts` entry: one
/// playlist per show, never one per episode.
///
/// For show entries (`type: "show"`), the name comes from `show_title` or
/// is derived from `permlink`. For episode entries (`type: "podcast"`),
/// the name is derived from `show_permlink` — never from the episode's
/// own `title`, which would name the playlist after the episode.
pub(crate) fn show_playlist(entry: &Value) -> Option<Playlist> {
    let episode_entry = is_episode(entry);
    let permlink = if episode_entry {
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
            .or_else(|| {
                // Followed-show list entries use a string `id` as the
                // permlink and have no `permlink` field. Numeric show ids are
                // not permlinks and must not be used here.
                if entry.get("type").and_then(|t| t.as_str()) == Some("show") {
                    entry.get("id").filter(|v| {
                        v.as_str()
                            .is_some_and(|s| s.chars().any(|c| c.is_alphabetic()))
                    })
                } else {
                    None
                }
            })
            .and_then(|s| s.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())?
            .to_string()
    };
    let name = if episode_entry {
        // Episode entries: derive the show name from show_permlink.
        naming::cap(&permlink.replace('-', " "))
    } else {
        entry
            .get("show_title")
            .or_else(|| entry.get("name"))
            .or_else(|| entry.get("title"))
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
    let followed = entry
        .get("followers")
        .and_then(|f| f.get("following"))
        .and_then(|v| v.as_bool());
    Some(Playlist {
        id: format!("{SHOW_PREFIX}{permlink}"),
        name,
        comment: None,
        owner,
        song_count: None,
        duration: 0,
        cover,
        starred: followed,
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

/// One playlist per unique show_permlink in `entries`, skipping shows `seen`
/// already holds, capped by the caller.
pub(crate) fn collect_shows(
    entries: Option<&Value>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Playlist>,
) {
    let Some(arr) = entries.and_then(|a| a.as_array()) else {
        return;
    };
    for entry in arr {
        if let Some(show) = show_playlist(entry) {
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
    fn shows_group_into_one_playlist_each() {
        let entries = serde_json::json!([
            { "type": "show", "id": 4449, "permlink": "Abo-Atash", "show_title": "Abo Atash", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4450, "show_permlink": "Abo-Atash", "title": "Abo Atash 126", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4451, "show_permlink": "Abo-Atash", "title": "Abo Atash 125", "podcast_artist": "DJ Taba" },
            { "type": "podcast", "id": 4460, "show_permlink": "Other", "title": "Other 1", "podcast_artist": "Someone" }
        ]);
        let mut seen = HashSet::new();
        let mut shows = Vec::new();
        collect_shows(Some(&entries), &mut seen, &mut shows);
        assert_eq!(shows.len(), 2);
        assert_eq!(shows[0].id, "podcast-show-Abo-Atash");
        assert_eq!(shows[0].name, "Abo Atash");
        assert_eq!(shows[0].owner.as_deref(), Some("DJ Taba"));
        // A second pass adds nothing: the same shows arrive twice in search.
        collect_shows(Some(&entries), &mut seen, &mut shows);
        assert_eq!(shows.len(), 2);
    }

    #[test]
    fn distinguishes_show_records_from_episode_records() {
        fn fixture(name: &str) -> Value {
            let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
            let mut raw = std::fs::read(path).unwrap();
            if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
                raw = raw[3..].to_vec();
            }
            serde_json::from_slice(&raw).unwrap()
        }
        let shows: Value = fixture("browse_podcast_shows");
        let episodes: Value = fixture("browse_podcast_trending");
        assert!(!is_episode(&shows[0]));
        assert!(is_episode(&episodes[0]));

        let incomplete_episode = serde_json::json!({
            "type": "podcast",
            "show_permlink": "Abo-Atash",
            "title": "Abo Atash 126"
        });
        assert!(is_episode(&incomplete_episode));
    }

    #[test]
    fn followed_show_entries_keep_their_permlink_and_follow_state() {
        let entry = serde_json::json!({
            "name": "Abo Atash",
            "id": "Abo-Atash",
            "type": "show",
            "followers": { "following": true }
        });
        let show = show_playlist(&entry).expect("followed show playlist");
        assert_eq!(show.id, "podcast-show-Abo-Atash");
        assert_eq!(show.starred, Some(true));

        let numeric_id = serde_json::json!({
            "name": "Abo Atash",
            "id": 4449,
            "type": "show",
            "followers": { "following": false }
        });
        assert!(show_playlist(&numeric_id).is_none());
    }
}
