//! Raw Radio Javan JSON shapes, extracted tolerantly into nori records.
//!
//! RJ varies record shapes by endpoint: `album` can be a dict or a string,
//! ids can be numbers, titles can be composite ('Artist - "Song"'). Everything
//! is optional at the source; nothing here trusts one shape.

use nori_plugin_sdk::types::{Artist, ArtistRef, Explicit, Playlist, Song};
use serde_json::Value;

use crate::naming;

/// A trimmed string field, skipping empties and non-strings.
fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// A number field (RJ sends some numbers as strings, e.g. counts).
fn num_of(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
}

/// An id field as a string, from a number or a string.
fn id_of(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// The album of a song record: (album id, album name, album artist). RJ puts
/// the album under `album` (a dict or a string), or flat as `album_id`,
/// `album_album` and `album_artist`.
pub fn album_parts(v: &Value) -> Option<(Option<String>, Option<String>, Option<String>)> {
    if let Some(album) = v.get("album") {
        if album.is_object() {
            let id = id_of(album, "id");
            let name = str_of(album, "album");
            let artist = str_of(album, "artist");
            if id.is_some() || name.is_some() || artist.is_some() {
                return Some((id, name, artist));
            }
        } else if let Some(name) = album.as_str() {
            let name = name.trim();
            if !name.is_empty() {
                return Some((
                    id_of(v, "album_id"),
                    Some(name.to_string()),
                    str_of(v, "album_artist"),
                ));
            }
        }
    }
    let id = id_of(v, "album_id");
    let name = str_of(v, "album_album");
    let artist = str_of(v, "album_artist");
    if id.is_some() || name.is_some() || artist.is_some() {
        return Some((id, name, artist));
    }
    None
}

/// The year of an ISO date string ("2026-12-03T...").
fn year_of(v: &Value, key: &str) -> u32 {
    str_of(v, key)
        .and_then(|s| s.get(..4).and_then(|y| y.parse::<u32>().ok()))
        .unwrap_or(0)
}

fn explicit_of(v: &Value) -> Explicit {
    match v.get("explicit").and_then(|e| e.as_bool()) {
        Some(true) => Explicit::Explicit,
        Some(false) => Explicit::Clean,
        None => Explicit::Unknown,
    }
}

fn starred_of(v: &Value) -> bool {
    // A present, non-null `vote` marks a liked song.
    matches!(v.get("vote"), Some(x) if !x.is_null())
}

/// The album reference for a song or album record. RJ's library save endpoint
/// wants the album-object id when the record carries one; the same id also
/// resolves through `mp3?id=<id>&album=1`. Fall back to the track id when no
/// matching album-object id is present.
fn album_reference_id(v: &Value, own_id: &str) -> String {
    let (dict_id, dict_name, _) = album_parts(v).unwrap_or((None, None, None));
    let dict_id = match dict_id {
        Some(id) if !id.trim().is_empty() => id,
        _ => return own_id.to_string(),
    };
    let top_album_id = id_of(v, "album_id");
    let top_album_name = str_of(v, "album_album")
        .or_else(|| v.get("album").and_then(Value::as_str).map(String::from));
    let same_album = top_album_id.as_deref() == Some(dict_id.as_str())
        || match (
            dict_name.as_deref(),
            top_album_name.as_deref().map(str::trim),
        ) {
            (Some(dict), Some(top)) => dict.eq_ignore_ascii_case(top),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => true,
        };
    if same_album {
        format!("{}{dict_id}", naming::LIBRARY_ALBUM_PREFIX)
    } else {
        own_id.to_string()
    }
}

/// RJ's library album item id from an album detail response. A track lookup
/// (`mp3?id=<track>`) names its album only as a string at the top level, yet
/// each of its `album_tracks` carries the album dict, whose id is what
/// `library_add_items` saves and `mp3?id=<id>&album=1` resolves.
pub fn album_dict_id(v: &Value) -> Option<String> {
    let tracks = v.get("album_tracks").and_then(Value::as_array)?;
    tracks.iter().find_map(|t| {
        t.get("album")
            .and_then(|a| id_of(a, "id"))
            .or_else(|| id_of(t, "album_id"))
    })
}

/// A song record (mp3 endpoint, browse lists, playlist items, liked songs).
pub fn song(v: &Value) -> Option<Song> {
    let id = id_of(v, "id")?;
    let (_, album_name, album_artist) = album_parts(v).unwrap_or((None, None, None));
    let artist_raw = str_of(v, "artist")
        .or(album_artist.clone())
        .unwrap_or_default();
    let artist = naming::pretty_artist(&artist_raw);
    let title_raw = str_of(v, "song")
        .or_else(|| str_of(v, "name"))
        .or_else(|| str_of(v, "title"))
        .unwrap_or_default();
    let title = naming::clean_title(&title_raw, &artist);
    if title.is_empty() {
        return None;
    }
    let album = album_name
        .or_else(|| str_of(v, "album"))
        .unwrap_or_default();
    // When RJ's record carries the album-object id, use that library id: it
    // resolves through `mp3?id=<id>&album=1` and is the id accepted by
    // `library_add_items`. Otherwise keep the track id as the fallback.
    let album_reference = album_reference_id(v, &id);
    let album_id = album_parts(v).map(|_| album_reference);
    let duration = num_of(v, "duration").map(|d| d.round() as u32).unwrap_or(0);
    let bpm = num_of(v, "bpm")
        .filter(|b| *b > 0.0 && *b < 1000.0)
        .map(|b| b as u32)
        .unwrap_or(0);
    let artists = if artist.is_empty() {
        Vec::new()
    } else {
        vec![ArtistRef {
            id: Some(artist.clone()),
            name: artist.clone(),
        }]
    };
    // A composite id keeps saved download names readable; `rj_id` recovers
    // the numeric id for every RJ endpoint call.
    let id = naming::record_id(&id, &artist, &title);
    Some(Song {
        id,
        title,
        artist: artist.clone(),
        artist_id: if artist.is_empty() {
            None
        } else {
            Some(artist.clone())
        },
        artists,
        album,
        album_id,
        cover: str_of(v, "photo"),
        duration,
        track: num_of(v, "track").map(|t| t as u32).unwrap_or(0),
        disc: 0,
        year: year_of(v, "created_at"),
        genre: None,
        starred: starred_of(v),
        external: false,
        explicit: explicit_of(v),
        replay_gain: None,
        bpm,
        rating: 0,
    })
}

/// A podcast episode record: `podcast_artist` is the DJ, not the show.
pub fn episode(v: &Value) -> Option<Song> {
    let id = id_of(v, "id")?;
    let dj = str_of(v, "podcast_artist")
        .or_else(|| str_of(v, "artist"))
        .unwrap_or_default();
    let artist = naming::pretty_artist(&dj);
    let title = naming::clean_title(&str_of(v, "title").unwrap_or_default(), &artist);
    if title.is_empty() {
        return None;
    }
    let duration = num_of(v, "duration").map(|d| d.round() as u32).unwrap_or(0);
    let artists = if artist.is_empty() {
        Vec::new()
    } else {
        vec![ArtistRef {
            id: Some(artist.clone()),
            name: artist.clone(),
        }]
    };
    // The show is the album in Nori's vocabulary: every episode of a show
    // groups under the show name and opens its album page ("show-..."). A
    // standalone mix carries an empty show_permlink and IS its own show.
    let show_permlink = str_of(v, "show_permlink")
        .filter(|s| !s.is_empty())
        .or_else(|| str_of(v, "permlink"));
    let album = str_of(v, "show_title")
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            show_permlink
                .clone()
                .map(|p| naming::cap(&p.replace('-', " ")))
                .unwrap_or_default()
        });
    let album_id = show_permlink.map(|p| format!("{}{p}", naming::SHOW_ALBUM_PREFIX));
    // Composite over the episode namespace: songs and episodes collide
    // numerically (`mp3?id` and `podcast?id` answer different records), so
    // episode ids carry the pod prefix. See `song()`.
    let id = naming::pod_record_id(&id, &artist, &title);
    Some(Song {
        id,
        title,
        artist: artist.clone(),
        artist_id: if artist.is_empty() {
            None
        } else {
            Some(artist.clone())
        },
        artists,
        album,
        album_id,
        cover: str_of(v, "photo"),
        duration,
        track: 0,
        disc: 0,
        year: year_of(v, "created_at"),
        genre: None,
        starred: starred_of(v),
        external: false,
        explicit: explicit_of(v),
        replay_gain: None,
        bpm: 0,
        rating: 0,
    })
}

/// An album record built from any song-shaped record carrying album fields.
/// An album detail answers its own id at the top level; use it when the
/// nested album carries none.
pub fn album(v: &Value) -> Option<nori_plugin_sdk::types::Album> {
    let (dict_id, name, artist) = album_parts(v)?;
    // Prefer the album-object id when it is available. It resolves through
    // `mp3?id=<id>&album=1` and is the id used by My Music's album library
    // save; otherwise use the entry's own id as the fallback.
    let own_id = id_of(v, "id").or_else(|| dict_id.clone())?;
    let id = album_reference_id(v, &own_id);
    let name = name.unwrap_or_default();
    let artist = naming::pretty_artist(&artist.unwrap_or_default());
    Some(nori_plugin_sdk::types::Album {
        id,
        name,
        artist,
        artist_id: None,
        cover: str_of(v, "photo"),
        song_count: num_of(v, "album_tracks_count")
            .map(|c| c as u32)
            .unwrap_or(0),
        duration: 0,
        year: num_of(v, "release_year").map(|y| y as u32).unwrap_or(0),
        released: None,
        kind: None,
        genre: None,
        starred: false,
        external: false,
    })
}

/// A playlist record (playlist detail, dash, search results).
pub fn playlist(v: &Value) -> Option<Playlist> {
    // Search results nest the record under `playlist`.
    let v = v.get("playlist").filter(|p| p.is_object()).unwrap_or(v);
    let id = id_of(v, "id")?;
    let name = str_of(v, "title").or_else(|| str_of(v, "name"))?;
    // Nori treats an absent owner as writable and otherwise compares the
    // owner's display name with the account login. RJ's own records say
    // `myplaylist:true` but use a display name such as "You Ebr", which does
    // not match that login. Leaving their owner absent keeps them in Nori's
    // playlist picker; followed public playlists keep their real owner and
    // remain read-only.
    let mine = v.get("myplaylist").and_then(|m| m.as_bool()) == Some(true);
    let owner = if mine {
        None
    } else {
        v.get("owner")
            .and_then(|o| o.get("display_name"))
            .and_then(|d| d.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| str_of(v, "created_by"))
    };
    let count = num_of(v, "items_count").or_else(|| num_of(v, "count"));
    Some(Playlist {
        id,
        name,
        comment: str_of(v, "caption"),
        owner,
        song_count: count.map(|c| c as u32),
        duration: 0,
        cover: str_of(v, "photo"),
        starred: None,
    })
}

/// An artist record.
pub fn artist(name: &str, photo: Option<&str>, album_count: Option<u32>) -> Artist {
    let name = naming::pretty_artist(name);
    Artist {
        id: name.clone(),
        name: name.clone(),
        cover: photo.map(|p| p.to_string()),
        image_url: photo.map(|p| p.to_string()),
        album_count,
        starred: false,
        external: false,
    }
}

/// The ids of an album detail's own tracks (`mp3?id=<album>&album=1`).
pub fn album_track_ids(v: &Value) -> Vec<String> {
    v.get("album_tracks")
        .and_then(Value::as_array)
        .map(|tracks| tracks.iter().filter_map(|t| id_of(t, "id")).collect())
        .unwrap_or_default()
}

/// Every item id of one kind the full My Music response currently holds. Used
/// to tell a song the listener saved from one an album save added for them.
pub fn library_wrapper_ids(v: &Value, kind: &str) -> Vec<String> {
    v.get("items")
        .and_then(|i| i.as_array())
        .map(|items| {
            items
                .iter()
                .filter(|w| w.get("item_type").and_then(|t| t.as_str()) == Some(kind))
                .filter_map(|w| id_of(w, "item_id"))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the full My Music response currently contains `id` with `kind`./// Likes are deliberately not consulted here: a heart and a library save are
/// separate RJ states. Deleted wrappers are not current My Music membership.
pub fn library_has_item(v: &Value, id: &str, kind: &str) -> bool {
    let Some(items) = v.get("items").and_then(|i| i.as_array()) else {
        return false;
    };
    items.iter().any(|wrapper| {
        if wrapper.get("item_type").and_then(|t| t.as_str()) != Some(kind) {
            return false;
        }
        let wrapper_id = id_of(wrapper, "item_id");
        let record_id = wrapper.get("item").and_then(|item| id_of(item, "id"));
        wrapper_id.as_deref() == Some(id) || record_id.as_deref() == Some(id)
    })
}

/// Songs and podcast episodes in RJ's full My Music response. Each library
/// entry wraps its record in `item`; only the record belongs in Nori.
pub fn library_songs(v: &Value) -> Vec<Song> {
    let mut seen = std::collections::HashSet::new();
    let mut songs = Vec::new();
    let Some(items) = v.get("items").and_then(|i| i.as_array()) else {
        return songs;
    };
    for wrapper in items {
        let kind = wrapper.get("item_type").and_then(|t| t.as_str());
        if kind != Some("mp3") && kind != Some("podcast") {
            continue;
        }
        let Some(item) = wrapper.get("item").filter(|i| i.is_object()) else {
            continue;
        };
        let parsed = if kind == Some("podcast") {
            if !crate::podcasts::is_episode(item) {
                continue;
            }
            episode(item)
        } else {
            song(item)
        };
        let Some(song) = parsed else { continue };
        // Library responses can contain the same record more than once. Keep
        // one song/episode per numeric RJ id, across the two id namespaces.
        let key = format!("{}:{}", naming::is_pod(&song.id), naming::rj_id(&song.id));
        if seen.insert(key) {
            songs.push(song);
        }
    }
    songs
}

/// One saved-album library entry. RJ's wrapper item id identifies the album
/// for add/remove; its tracks provide the name, artist and resolvable detail.
pub fn library_album_entry(wrapper: &Value) -> Option<nori_plugin_sdk::types::Album> {
    if wrapper.get("item_type").and_then(|t| t.as_str()) != Some("album") {
        return None;
    }
    let library_id = id_of(wrapper, "item_id")?;
    if library_id.trim().is_empty() {
        return None;
    }
    library_album(wrapper.get("item")?, &library_id)
}

/// Map a full album record from `library?full=1` to a Nori album. The id is
/// namespaced so opening it can use RJ's `album=1` detail endpoint. The saved
/// membership stays in `starred` so Nori's album detail heart toggles the explicit
/// My Music save; Favorites filtering does not treat that flag as an album Like.
pub fn library_album(v: &Value, library_id: &str) -> Option<nori_plugin_sdk::types::Album> {
    if library_id.trim().is_empty() {
        return None;
    }
    let track = v
        .get("album_tracks")
        .and_then(|t| t.as_array())
        .and_then(|tracks| tracks.first());
    let parsed = track.and_then(album).or_else(|| album(v));
    let mut album = match parsed {
        Some(album) => album,
        None => {
            let name = str_of(v, "album_name").or_else(|| str_of(v, "album_album"))?;
            let artist = naming::pretty_artist(
                &str_of(v, "artist")
                    .or_else(|| str_of(v, "album_artist"))
                    .unwrap_or_default(),
            );
            let song_count = num_of(v, "album_tracks_count")
                .map(|c| c as u32)
                .or_else(|| {
                    v.get("album_tracks")
                        .and_then(|t| t.as_array())
                        .map(|tracks| tracks.len() as u32)
                })
                .unwrap_or(0);
            nori_plugin_sdk::types::Album {
                id: String::new(),
                name,
                artist,
                artist_id: None,
                cover: str_of(v, "photo").or_else(|| str_of(v, "photo_large")),
                song_count,
                duration: 0,
                year: num_of(v, "release_year").map(|y| y as u32).unwrap_or(0),
                released: None,
                kind: None,
                genre: None,
                starred: false,
                external: false,
            }
        }
    };
    if album.name.is_empty() {
        album.name = str_of(v, "album_name")
            .or_else(|| str_of(v, "album_album"))
            .unwrap_or_default();
    }
    if album.artist.is_empty() {
        album.artist = naming::pretty_artist(
            &str_of(v, "artist")
                .or_else(|| str_of(v, "album_artist"))
                .unwrap_or_default(),
        );
    }
    if album.cover.is_none() {
        album.cover = str_of(v, "photo").or_else(|| str_of(v, "photo_large"));
    }
    album.id = format!("{}{library_id}", naming::LIBRARY_ALBUM_PREFIX);
    album.starred = true;
    Some(album)
}

/// All currently saved albums, deduplicated by their display identity. RJ can
/// return the same album more than once when its library changes.
pub fn library_albums(v: &Value) -> Vec<nori_plugin_sdk::types::Album> {
    let mut seen = std::collections::HashSet::new();
    let mut albums = Vec::new();
    let Some(items) = v.get("items").and_then(|i| i.as_array()) else {
        return albums;
    };
    for wrapper in items {
        let Some(album) = library_album_entry(wrapper) else {
            continue;
        };
        let key = format!(
            "{}{}",
            album.name.to_lowercase(),
            album.artist.to_lowercase()
        );
        if album.name.is_empty() || !seen.insert(key) {
            continue;
        }
        albums.push(album);
    }
    albums
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let mut raw = std::fs::read(path).expect(name);
        // Recorded fixtures may carry a UTF-8 BOM.
        if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
            raw = raw[3..].to_vec();
        }
        serde_json::from_slice(&raw).unwrap()
    }

    #[test]
    fn parses_a_song_record() {
        let s = song(&fixture("song")).expect("song");
        // Composite id: numeric RJ id plus a readable slug.
        assert_eq!(s.id, "160883-Sami-Beigi-To-Baladi-Mano");
        assert_eq!(naming::rj_id(&s.id), "160883");
        assert_eq!(s.title, "To Baladi Mano");
        assert_eq!(s.artist, "Sami Beigi");
        assert_eq!(s.duration, 206);
        assert!(s.cover.is_some());
        assert!(!s.starred);
    }

    #[test]
    fn parses_a_podcast_episode_with_dj_artist() {
        let s = episode(&fixture("podcast_episode")).expect("episode");
        assert_eq!(naming::rj_id(&s.id), "5576");
        // Episode ids carry the pod prefix over the numeric id.
        assert!(s.id.starts_with("pod-5576-"));
        // podcast_artist is the DJ, kept as the artist.
        assert!(!s.artist.is_empty());
        assert!(s.title.contains("Dance Station"));
    }

    #[test]
    fn episode_groups_under_its_show_album() {
        // The show is the album in Nori's vocabulary: episodes group under
        // the show name and open its album page.
        let v = json!({
            "id": 4449, "title": "Abo Atash 127", "podcast_artist": "DJ Taba",
            "show_title": "Abo Atash", "show_permlink": "Abo-Atash",
            "permlink": "Abo-Atash-127", "created_at": "2024-07-29",
        });
        let e = episode(&v).expect("episode");
        assert_eq!(e.album, "Abo Atash");
        assert_eq!(e.album_id.as_deref(), Some("show-Abo-Atash"));
        assert_eq!(e.artist, "DJ Taba");
    }

    #[test]
    fn a_standalone_mix_groups_under_its_own_show() {
        let v = json!({
            "id": 5226, "title": "New Year Mix 2026", "podcast_artist": "Deejay Al",
            "show_permlink": "", "permlink": "New-Year-Mix-2026-Deejay-Al",
        });
        let e = episode(&v).expect("episode");
        assert_eq!(
            e.album_id.as_deref(),
            Some("show-New-Year-Mix-2026-Deejay-Al")
        );
    }

    #[test]
    fn album_reference_uses_library_album_id_when_known() {
        // RJ's nested album id is the My Music album item id, and it resolves
        // through `mp3?id=<id>&album=1`. The track id stays the fallback.
        let v = json!({
            "id": 45044,
            "song": "Some Track",
            "artist": "Farshad Jamali",
            "album": { "id": 1304, "album": "Majnoune Aan Leili Kojast", "artist": "Farshad Jamali" }
        });
        let s = song(&v).expect("song");
        assert_eq!(s.album_id.as_deref(), Some("library-album-1304"));
        assert_eq!(s.album, "Majnoune Aan Leili Kojast");
    }

    #[test]
    fn album_reference_falls_back_when_album_dict_mismatches() {
        let v = json!({
            "id": 45044,
            "song": "Some Track",
            "artist": "Farshad Jamali",
            "album_album": "Another Album",
            "album": { "id": 1304, "album": "Majnoune Aan Leili Kojast", "artist": "Farshad Jamali" }
        });
        let s = song(&v).expect("song");
        assert_eq!(s.album_id.as_deref(), Some("45044"));
        assert_eq!(s.album, "Majnoune Aan Leili Kojast");
    }

    #[test]
    fn album_tracks_and_library_wrappers_are_read_by_kind() {
        // An album detail lists its own songs; those are the ones an album save
        // fans out into My Music.
        let detail = json!({
            "id": 173,
            "album_tracks": [{ "id": 8586 }, { "id": 8587 }, { "title": "no id" }]
        });
        assert_eq!(album_track_ids(&detail), ["8586", "8587"]);
        assert!(album_track_ids(&json!({ "id": 173 })).is_empty());
        // The library answer wraps each item, so "what did the listener already
        // save" is read off the wrappers of one kind only.
        let lib = json!({
            "items": [
                { "item_id": 8586, "item_type": "mp3" },
                { "item_id": 1653, "item_type": "podcast" },
                { "item_id": 4604, "item_type": "album" },
                { "item_id": 99, "item_type": "mp3", "deleted_at": "2026-01-01" }
            ]
        });
        assert_eq!(library_wrapper_ids(&lib, "mp3"), ["8586", "99"]);
        assert_eq!(library_wrapper_ids(&lib, "album"), ["4604"]);
        assert!(library_wrapper_ids(&lib, "video").is_empty());
    }

    #[test]
    fn album_dict_id_comes_from_the_tracks_of_a_track_lookup() {
        // `mp3?id=<track>` names its album as a bare string at the top level,
        // yet its tracks carry RJ's library album item, which is what a My
        // Music album save must send.
        let v = json!({
            "id": 91750,
            "song": "Khoshhalam",
            "artist": "Stella",
            "album": "Kheili Mamnoon",
            "album_tracks": [
                { "id": 91750, "album": { "id": 2152, "album": "Kheili Mamnoon" } },
                { "id": 91755, "album": { "id": 2152, "album": "Kheili Mamnoon" } }
            ]
        });
        assert_eq!(album_dict_id(&v).as_deref(), Some("2152"));
        // A flat album id on the tracks resolves too.
        let flat = json!({ "album_tracks": [{ "id": 1, "album_id": 65 }] });
        assert_eq!(album_dict_id(&flat).as_deref(), Some("65"));
        // No tracks and no album id: nothing to resolve.
        let none = json!({ "id": 91750, "album": "Kheili Mamnoon" });
        assert_eq!(album_dict_id(&none), None);
    }

    #[test]
    fn artist_reference_carries_a_resolvable_id() {
        let v = json!({ "id": 60144, "song": "Abo Atash", "artist": "Hassan Noorafshan" });
        let s = song(&v).expect("song");
        assert_eq!(s.artist_id.as_deref(), Some("Hassan Noorafshan"));
        assert_eq!(s.artists[0].id.as_deref(), Some("Hassan Noorafshan"));
    }

    #[test]
    fn a_standalone_mix_is_its_own_show() {
        // Mixes carry an empty show_permlink; the entry's own permlink names
        // the show, so it resolves and plays instead of answering nothing.
        let v = json!({
            "id": 5226,
            "title": "New Year Mix 2026",
            "podcast_artist": "Deejay Al",
            "permlink": "New-Year-Mix-2026-Deejay-Al",
            "show_permlink": "",
            "link": "https://host2.rjmedia-content.app/media/podcast/mp3-192/5226-x.mp3"
        });
        let e = episode(&v).expect("episode");
        assert!(naming::is_pod(&e.id));
        assert_eq!(e.artist.as_str(), "Deejay Al");
        let (url, _) = naming::media_link(&v).expect("media link");
        assert_eq!(
            url,
            "https://host2.rjmedia-content.app/media/podcast/mp3-192/5226-x.mp3"
        );
    }

    #[test]
    fn a_premium_episode_falls_back_to_its_preview() {
        // Premium episodes omit every link field; media_link must still
        // answer so the provider can derive the full-quality file.
        let v = json!({
            "id": 5501,
            "title": "Paradox 1",
            "podcast_artist": "DJ Daavi",
            "premium_only": true,
            "preview_link": "https://host2.rjmedia-content.app/media/podcast/preview/5501-1d160e49181a052.mp3"
        });
        let (url, quality) = naming::media_link(&v).expect("preview fallback");
        assert_eq!(quality, "preview");
        assert!(url.ends_with("/preview/5501-1d160e49181a052.mp3"));
    }

    #[test]
    fn parses_an_album_detail() {
        let v = fixture("album_detail");
        let a = album(&v).expect("album");
        assert_eq!(a.id, "1947");
        assert!(!a.name.is_empty());
    }

    #[test]
    fn album_from_a_song_entry_uses_library_album_id_when_known() {
        let v = json!({
            "id": 45044,
            "song": "Some Track",
            "artist": "Farshad Jamali",
            "album": { "id": 1304, "album": "Majnoune Aan Leili Kojast", "artist": "Farshad Jamali" }
        });
        let a = album(&v).expect("album");
        assert_eq!(a.id, "library-album-1304");
        assert_eq!(a.name, "Majnoune Aan Leili Kojast");
        assert_eq!(a.artist, "Farshad Jamali");
    }

    #[test]
    fn parses_a_playlist_detail() {
        let v = fixture("playlist_detail");
        let p = playlist(&v).expect("playlist");
        assert_eq!(p.id, "fa1b2a5c347f");
        assert_eq!(p.name, "Best of Sasy");
        assert_eq!(p.song_count, Some(32));
        let items = v.get("items").and_then(|i| i.as_array()).unwrap();
        let s = song(&items[0]).expect("playlist item song");
        assert_eq!(naming::rj_id(&s.id), "160886");
    }

    #[test]
    fn own_playlists_stay_editable_in_nori() {
        let own = json!({
            "id": "own-playlist",
            "title": "test",
            "myplaylist": true,
            "owner": { "display_name": "You Ebr" }
        });
        let p = playlist(&own).expect("own playlist");
        assert_eq!(
            p.owner, None,
            "Nori must not compare RJ's display name with its login"
        );

        let followed = json!({
            "id": "followed-playlist",
            "title": "Radio Javan picks",
            "myplaylist": false,
            "owner": { "display_name": "Radio Javan" }
        });
        let p = playlist(&followed).expect("followed playlist");
        assert_eq!(p.owner.as_deref(), Some("Radio Javan"));
    }

    #[test]
    fn full_library_unwraps_songs_episodes_and_saved_albums() {
        let mp3 = json!({
            "id": 100,
            "song": "Saved Song",
            "artist": "Some Artist",
            "type": "mp3"
        });
        let v = json!({
            "items": [
                { "item_type": "mp3", "item": mp3.clone() },
                { "item_type": "mp3", "item": mp3.clone() },
                { "item_type": "podcast", "item": {
                    "id": 4449,
                    "type": "podcast",
                    "title": "Abo Atash 127",
                    "podcast_artist": "DJ Taba",
                    "show_permlink": "Abo-Atash",
                    "permlink": "Abo-Atash-127"
                } },
                { "item_type": "album", "item_id": 155, "item": {
                    "id": 8343,
                    "artist": "Dariush",
                    "album_name": "Ahay Mardome Donya",
                    "album_tracks": [{
                        "id": 8343,
                        "song": "Ahay Mardome Donya",
                        "artist": "Dariush",
                        "album": {
                            "id": 155,
                            "album": "Ahay Mardome Donya",
                            "artist": "Dariush"
                        }
                    }]
                } }
            ]
        });
        let songs = library_songs(&v);
        assert_eq!(songs.len(), 2, "duplicate library rows are removed");
        assert!(songs.iter().any(|s| !s.id.starts_with("pod-")));
        assert!(songs.iter().any(|s| s.id.starts_with("pod-")));

        let albums = library_albums(&v);
        assert_eq!(albums.len(), 1);
        assert!(albums[0].starred);
        assert_eq!(albums[0].id, "library-album-155");
        assert_eq!(albums[0].name, "Ahay Mardome Donya");
    }

    #[test]
    fn library_membership_is_separate_from_likes() {
        let saved = json!({
            "items": [{
                "item_id": 1653,
                "item_type": "podcast",
                "item": { "id": 1653, "title": "Abo Atash 99", "type": "podcast", "vote": "5" }
            }]
        });
        assert!(library_has_item(&saved, "1653", "podcast"));
        assert!(!library_has_item(&saved, "1653", "mp3"));
        assert!(!library_has_item(&saved, "1654", "podcast"));
        assert!(!library_has_item(
            &json!({ "items": [] }),
            "1653",
            "podcast"
        ));
    }

    #[test]
    fn parses_liked_songs_with_votes() {
        let liked = fixture("liked");
        let arr = liked.as_array().unwrap();
        let first = song(&arr[0]).expect("liked song");
        // A liked song carries a `vote`.
        assert!(first.starred);
    }
}
