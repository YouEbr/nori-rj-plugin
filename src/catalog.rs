//! Catalog browsing and search: home shelves, artist records, album dedupe
//! and song merging.

use std::collections::HashSet;

use nori_plugin_sdk::types::{Album, Artist, Song};
use serde_json::Value;

use crate::api::RjClient;
use crate::wire;

/// Up to `pages` browse pages, concatenated; a short page ends the walk.
/// RJ serves 20 items per browse page.
pub(crate) fn browse_pages(c: &mut RjClient, endpoint: &str, kind: &str, pages: u32) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for page in 1..=pages {
        match c.browse(endpoint, kind, page) {
            Ok(items) => {
                let short = items.len() < 20;
                out.extend(items);
                if short {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    out
}

/// Search artist entries carry a name and a photo; map them to records with
/// artwork instead of bare names.
pub(crate) fn search_artists(v: &Value) -> Vec<Artist> {
    fn from_entry(e: &Value) -> Option<Artist> {
        if let Some(name) = e.as_str() {
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            return Some(wire::artist(name, None, None));
        }
        let name = e
            .get("name")
            .or_else(|| e.get("query"))
            .or_else(|| e.get("artist"))
            .and_then(|s| s.as_str())?;
        let photo = e
            .get("photo")
            .or_else(|| e.get("thumbnail"))
            .and_then(|s| s.as_str());
        Some(wire::artist(name, photo, None))
    }

    let mut artists: Vec<Artist> = Vec::new();
    let entries = if v.is_array() {
        v.as_array()
    } else {
        v.get("artists").and_then(|a| a.as_array())
    };
    if let Some(arr) = entries {
        artists = arr.iter().filter_map(from_entry).collect();
    }
    if artists.is_empty() {
        if let Some(names) = v.get("artists_name").and_then(|a| a.as_array()) {
            artists = names
                .iter()
                .filter_map(|e| e.as_str())
                .map(|name| wire::artist(name, None, None))
                .collect();
        }
    }
    artists
}

/// The dedupe key of an album record: name and artist lowercased. Track ids
/// are unique per song, so keying by id never collapses songs of one album;
/// keying by name and artist keeps one record per album.
pub(crate) fn album_key(a: &Album) -> String {
    format!("{}{}", a.name.to_lowercase(), a.artist.to_lowercase())
}

/// Songs from `extra`, appended after `songs` with duplicates dropped by id.
/// The artist endpoint's mixes extend a search the query's artist answers.
pub(crate) fn merge_songs(
    songs: &mut Vec<Song>,
    seen: &mut HashSet<String>,
    extra: Option<&Value>,
) {
    let Some(arr) = extra.and_then(|a| a.as_array()) else {
        return;
    };
    for entry in arr {
        if let Some(song) = wire::song(entry) {
            if seen.insert(song.id.clone()) {
                songs.push(song);
            }
        }
    }
}

pub(crate) fn songs_of(items: Option<&Value>) -> Vec<Song> {
    items
        .and_then(|a| a.as_array())
        .map(|arr| arr.iter().filter_map(wire::song).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_artists_carry_their_picture() {
        let v = serde_json::json!({
            "artists": [
                {
                    "type": "artist",
                    "name": "DJ Taba",
                    "id": "DJ-Taba",
                    "photo": "https://assets.rjassets.com/dj-taba.jpg",
                    "thumbnail": "https://assets.rjassets.com/dj-taba-thumb.jpg",
                }
            ]
        });
        let artists = search_artists(&v);
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].name, "DJ Taba");
        assert_eq!(
            artists[0].cover.as_deref(),
            Some("https://assets.rjassets.com/dj-taba.jpg")
        );
        assert_eq!(
            artists[0].image_url.as_deref(),
            Some("https://assets.rjassets.com/dj-taba.jpg")
        );
    }

    #[test]
    fn artist_library_accepts_plain_names() {
        let v = serde_json::json!({ "artists_name": ["DJ Taba"] });
        let artists = search_artists(&v);
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].name, "DJ Taba");
    }

    #[test]
    fn artist_library_accepts_raw_array_response() {
        let v = serde_json::json!([{
            "name": "Mansour",
            "photo": "https://assets.rjassets.com/mansour.jpg"
        }]);
        let artists = search_artists(&v);
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].name, "Mansour");
        assert_eq!(
            artists[0].cover.as_deref(),
            Some("https://assets.rjassets.com/mansour.jpg")
        );
    }

    #[test]
    fn artist_songs_merge_without_duplicates() {
        let mut songs: Vec<Song> = Vec::new();
        let mut seen = HashSet::new();
        let existing =
            wire::song(&serde_json::json!({ "id": 100, "song": "First", "artist": "A" })).unwrap();
        songs.push(existing.clone());
        seen.insert(existing.id.clone());
        let extra = serde_json::json!([
            { "id": 100, "song": "First", "artist": "A" },
            { "id": 101, "song": "Mix", "artist": "A" }
        ]);
        merge_songs(&mut songs, &mut seen, Some(&extra));
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[1].id, "101-A-Mix");
    }

    #[test]
    fn albums_dedupe_by_name_and_artist() {
        // Two songs of one album carry different track ids: id-dedupe would
        // keep both records, name-and-artist keeps one.
        let album = |id: &str| Album {
            id: id.to_string(),
            name: "The Album".into(),
            artist: "Some Artist".into(),
            artist_id: None,
            cover: None,
            song_count: 0,
            duration: 0,
            year: 0,
            released: None,
            kind: None,
            genre: None,
            starred: false,
            external: false,
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut kept: Vec<Album> = Vec::new();
        for a in [album("45044"), album("45045")] {
            if !a.name.is_empty() && seen.insert(album_key(&a)) {
                kept.push(a);
            }
        }
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "45044");
    }
}
