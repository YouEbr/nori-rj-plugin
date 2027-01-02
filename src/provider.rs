//! The provider extension point: catalog browsing, search, playback, likes,
//! follows, playlists and podcasts over the RJ API.
//!
//! Podcasts are represented as playlists (see [`crate::podcasts`]): a show is
//! a playlist of its episodes, and an episode's "go to album" opens the
//! show as an album page.

use std::collections::{HashMap, HashSet};

use nori_plugin_sdk::log;
use nori_plugin_sdk::provider;
use nori_plugin_sdk::types::{AlbumPage, ArtistPage, Error, ErrorKind, Found, PlaylistPage, Shelf};
use nori_plugin_sdk::Provider;
use serde_json::Value;

use crate::account::liked_songs;
use crate::api::RjClient;
use crate::catalog::{album_key, browse_pages, merge_songs, search_artists, songs_of};
use crate::naming;
use crate::podcasts::{
    collect_shows, episode_artwork, is_episode, show_playlist, PODCAST_PREFIX, SHOW_PREFIX,
};
use crate::util::{created_at, guest_marker, stream_url};
use crate::wire;
use crate::NoriRj;

#[cfg(not(test))]
fn playlist_page(
    playlist: &nori_plugin_sdk::types::Playlist,
    songs: Vec<nori_plugin_sdk::types::Song>,
) -> PlaylistPage {
    PlaylistPage {
        playlist: nori_plugin_sdk::types::Playlist {
            id: playlist.id.clone(),
            name: playlist.name.clone(),
            comment: playlist.comment.clone(),
            owner: playlist.owner.clone(),
            song_count: playlist.song_count,
            duration: playlist.duration,
            cover: playlist.cover.clone(),
            starred: playlist.starred,
        },
        songs,
    }
}

/// Duplicate browse episodes are skipped, but show records must not consume
/// the episode id: RJ gives a show and its latest episode the same numeric id.
fn skip_duplicate_episode(entry: &Value, seen: &mut HashSet<String>) -> bool {
    if !is_episode(entry) {
        return false;
    }
    let id_key = entry
        .get("id")
        .and_then(|i| i.as_u64())
        .map(|i| i.to_string())
        .or_else(|| {
            entry
                .get("permlink")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    !id_key.is_empty() && !seen.insert(id_key)
}

/// The newest episode title for a landing-page card. RJ's numeric ids increase
/// with episode chronology; episode numbers themselves are not ids.
fn newest_episode_title(entries: &[Value]) -> Option<String> {
    let newest = entries
        .iter()
        .filter(|e| is_episode(e))
        .max_by_key(|e| e.get("id").and_then(|i| i.as_u64()).unwrap_or(0))?;
    let title = newest.get("title")?.as_str()?.trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

/// Apply the orders that the album record can represent. RJ's My Music
/// response is already newest-first and has no play-count field for Frequent;
/// those orders therefore keep the source order rather than inventing one.
fn order_albums(albums: &mut Vec<nori_plugin_sdk::types::Album>, sort: &provider::AlbumSort) {
    use provider::AlbumSort;
    match sort {
        AlbumSort::Alphabetical => {
            albums.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.artist.to_lowercase().cmp(&b.artist.to_lowercase()))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }
        AlbumSort::Starred => {
            // RJ albums have no separate Like/Follow state. A saved album's
            // `starred` flag is its My Music membership for the album detail
            // heart, not a Favorite, so Favorites must not include it.
            albums.clear();
        }
        AlbumSort::Random => {
            use std::hash::BuildHasher;
            let random = std::collections::hash_map::RandomState::new();
            albums.sort_by_cached_key(|album| random.hash_one(&album.id));
        }
        _ => {}
    }
}

/// Ensure the session is signed in before reading account-only shelves. A
/// guest still has an anonymous HTTP client, but has no followed-show list.
fn signed_in_client(provider: &mut NoriRj) -> Option<&mut RjClient> {
    if provider.authed().is_err() || !provider.signed_in {
        return None;
    }
    provider.client.as_mut()
}

/// RJ's followed-shows endpoint is the source for both Favorites and the
/// Library Playlists shelf. Nori has no separate Podcasts section, so these
/// shows are represented as starred playlist records rather than dropped.
fn followed_show_playlists(provider: &mut NoriRj) -> Vec<nori_plugin_sdk::types::Playlist> {
    let Some(c) = signed_in_client(provider) else {
        return Vec::new();
    };
    let Ok(entries) = c.followed_shows() else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(show_playlist)
        .map(|mut playlist| {
            playlist.starred = Some(true);
            playlist
        })
        .collect()
}

/// Query RJ's followed-shows list without treating a failed/expired session as
/// an explicit unfollow. The show detail's own `followers.following` value is
/// preserved when this read is unavailable.
fn show_follow_state(provider: &mut NoriRj, permlink: &str) -> Option<bool> {
    let c = signed_in_client(provider)?;
    let entries = c.followed_shows().ok()?;
    Some(entries.iter().any(|entry| {
        entry
            .get("id")
            .and_then(|v| v.as_str())
            .or_else(|| entry.get("permlink").and_then(|v| v.as_str()))
            .is_some_and(|id| id.eq_ignore_ascii_case(permlink))
    }))
}

impl Provider for NoriRj {
    fn info(&mut self) -> Option<provider::ProviderInfo> {
        Some(provider::ProviderInfo {
            fields: vec![
                provider::FieldSpec {
                    field: provider::Field::User,
                    advanced: false,
                },
                provider::FieldSpec {
                    field: provider::Field::Password,
                    advanced: false,
                },
            ],
            sign_in: Vec::new(),
            identities: None,
        })
    }

    fn ready(&mut self, _profile: provider::Profile) -> bool {
        // Match the desktop client: the add button stays clickable at all
        // times, and check() verifies the credentials when it is pressed, so
        // the button never greys out by field order on any client.
        true
    }

    fn check(&mut self, profile: provider::Profile) -> Result<provider::Profile, Error> {
        let user = profile.user.trim();
        log::write(
            log::Level::Info,
            &format!(
                "check: user={} password_len={}",
                user,
                profile.password.len()
            ),
        );
        // Nori re-validates the add button when the identity field changes, so
        // filling email-then-password left it greyed while password-then-email
        // enabled it. Enabling as soon as either field is present makes the
        // button order-independent; the real auth probe runs only when both are
        // filled (a wrong password still blocks).
        // The add button enables as soon as a field is present (order-
        // independent), but clicking it must still verify: require both fields
        // and probe the account, so a half-filled or gibberish profile is
        // rejected instead of silently added.
        if user.eq_ignore_ascii_case("guest") {
            // Typed marker: skip the account entirely.
            return Ok(profile);
        }
        if user.is_empty() && profile.password.is_empty() {
            // Two-step confirmation: the first empty tap asks, the second
            // proceeds as a guest.
            self.empty_adds += 1;
            if self.empty_adds == 1 {
                return Err(Error {
                    kind: ErrorKind::Refused,
                    detail: "Leave the boxes empty and tap Add again to continue as a guest".into(),
                });
            }
            return Ok(profile);
        }
        if user.is_empty() || profile.password.is_empty() {
            return Err(Error {
                kind: ErrorKind::Refused,
                detail: "Fill both fields, or leave both empty to continue as a guest".into(),
            });
        }
        let mut c = RjClient::new();
        // Probe the account so a wrong password blocks the add button. Only a
        // clear auth rejection does: a transport or parse hiccup (which is what
        // greyed the button on Android) must not disable it — the real login
        // still runs on open().
        // Fail loudly: any probe failure blocks the add. A clear rejection
        // gets a plain, human message; anything else (network, timeout,
        // server) is surfaced as-is rather than letting the add through.
        match c
            .app_config()
            .and_then(|_| c.login(profile.user.trim(), &profile.password))
        {
            Ok(_) => Ok(profile),
            Err(e) if matches!(e.kind, ErrorKind::Unauthorized) => Err(Error {
                kind: ErrorKind::Refused,
                detail: "Incorrect email or password.".into(),
            }),
            Err(e) => {
                log::write(
                    log::Level::Info,
                    &format!("check: failed {:?}: {}", e.kind, e.detail),
                );
                Err(e)
            }
        }
    }

    fn rules(&mut self, profile: provider::Profile, guest: bool) -> Option<provider::ProfileRules> {
        let has_account = !guest && !guest_marker(&profile.user);
        Some(provider::ProfileRules {
            account: has_account && !self.ended,
            downloads: true,
            radio: false,
            feed: true,
            stars: has_account,
            scrobbles: false,
            sections: {
                let mut sections = vec![
                    provider::LibrarySection::Songs,
                    provider::LibrarySection::Favorites,
                    provider::LibrarySection::Artists,
                    provider::LibrarySection::Playlists,
                ];
                // RJ My Music has saved albums; Nori derives its Library tabs
                // from these sections, so offer Albums for signed-in profiles.
                if has_account {
                    sections.push(provider::LibrarySection::Albums);
                }
                sections
            },
            measures: false,
            // One song ahead: RJ resolves streams cheaply.
            ahead: Some(1),
        })
    }

    fn open(&mut self, profile: provider::Profile) {
        self.email = profile.user.trim().to_string();
        self.password = profile.password.clone();
        self.client = None;
        self.signed_in = false;
        self.ended = false;
        self.empty_adds = 0;
        self.streams.clear();
        self.library = None;
    }

    fn read(&mut self, request: provider::Request) -> Result<provider::Page, Error> {
        match request {
            provider::Request::HomeFeed => {
                let mut c = self.anon();
                let mut shelves: Vec<Shelf> = Vec::new();
                // Up to ten browse pages per shelf (200 items): the website's
                // expanded lists run far past the first page; ten pages keep
                // home close to them without walking every page.
                for (title, kind) in [
                    ("Trending", "trending"),
                    ("Popular", "popular"),
                    ("Featured", "featured"),
                ] {
                    let items = browse_pages(&mut c, "mp3s", kind, 10);
                    let mut seen: HashSet<String> = HashSet::new();
                    let mut songs: Vec<nori_plugin_sdk::types::Song> = items
                        .iter()
                        .filter_map(wire::song)
                        .filter(|s| seen.insert(s.id.clone()))
                        .collect();
                    songs.truncate(200);
                    if !songs.is_empty() {
                        shelves.push(Shelf {
                            title: title.to_string(),
                            songs,
                            albums: Vec::new(),
                            artists: Vec::new(),
                            playlists: Vec::new(),
                        });
                    }
                }
                // Albums shelf: one record per album name+artist (track ids
                // differ per song, so id dedupe would never collapse them).
                let album_items = browse_pages(&mut c, "mp3s", "albums", 10);
                let mut seen: HashSet<String> = HashSet::new();
                let albums: Vec<nori_plugin_sdk::types::Album> = album_items
                    .iter()
                    .filter_map(wire::album)
                    .filter(|a| !a.name.is_empty() && seen.insert(album_key(a)))
                    .take(200)
                    .collect();
                if !albums.is_empty() {
                    shelves.push(Shelf {
                        title: "Albums".to_string(),
                        songs: Vec::new(),
                        albums,
                        artists: Vec::new(),
                        playlists: Vec::new(),
                    });
                }
                // Podcasts shelf: shows as playlists (see the module docs).
                // RJ lists far more shows than one browse kind carries: the
                // kinds are unioned, deduped by show. Cards show the show
                // name (from the show record), newest first.
                let mut seen_shows: HashSet<String> = HashSet::new();
                let mut by_show: HashMap<String, Vec<Value>> = HashMap::new();
                let mut seen_entries: HashSet<String> = HashSet::new();
                for kind in ["shows", "popular", "featured", "talk"] {
                    for entry in browse_pages(&mut c, "podcasts", kind, 10) {
                        let perm = entry
                            .get("show_permlink")
                            .or_else(|| entry.get("permlink"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if perm.is_empty() {
                            continue;
                        }
                        // Deduplicate episodes across browse kinds. Show
                        // records share ids with episodes and must not dedupe
                        // them away.
                        if skip_duplicate_episode(&entry, &mut seen_entries) {
                            continue;
                        }
                        by_show.entry(perm).or_default().push(entry);
                    }
                }
                // Cache the episodes by show permlink so the playlist page can
                // resolve them without re-searching (the search API does not
                // match on show_permlink reliably). Only cache episode entries
                // (type "podcast") — show entries carry the show name as title.
                for (perm, entries) in &by_show {
                    let episodes = entries.iter().filter(|e| is_episode(e)).cloned().collect();
                    self.cache_episodes(perm.as_str(), episodes);
                }
                let mut podcasts: Vec<(String, nori_plugin_sdk::types::Playlist)> = Vec::new();
                for (_perm, entries) in by_show {
                    let show = entries
                        .iter()
                        .find_map(|e| {
                            if is_episode(e) {
                                None
                            } else {
                                show_playlist(e)
                            }
                        })
                        .or_else(|| entries.first().and_then(show_playlist));
                    let Some(mut show) = show else {
                        continue;
                    };
                    if seen_shows.insert(show.id.clone()) {
                        if let Some(title) = newest_episode_title(&entries) {
                            show.name = title;
                        }
                        // ISO dates sort lexicographically.
                        let at = entries
                            .iter()
                            .map(created_at)
                            .max()
                            .unwrap_or("")
                            .to_string();
                        podcasts.push((at, show));
                    }
                }
                podcasts.sort_by(|a, b| b.0.cmp(&a.0));
                let podcasts: Vec<nori_plugin_sdk::types::Playlist> =
                    podcasts.into_iter().map(|(_, p)| p).take(200).collect();
                if !podcasts.is_empty() {
                    shelves.push(Shelf {
                        title: "Podcasts".to_string(),
                        songs: Vec::new(),
                        albums: Vec::new(),
                        artists: Vec::new(),
                        playlists: podcasts,
                    });
                }
                Ok(provider::Page::Feed(shelves))
            }
            provider::Request::Search((query, ..)) => {
                let mut c = self.anon();
                let v = c.search(&query)?;
                let mut songs = songs_of(v.get("mp3s"));
                let mut seen: HashSet<String> = songs.iter().map(|s| s.id.clone()).collect();
                // Podcast episodes also answer as songs: add them so a
                // search for a show lists its episodes, not just the show
                // album. Deduplicated by id against the mp3s above.
                if let Some(arr) = v.get("podcasts").and_then(|a| a.as_array()) {
                    for entry in arr {
                        if !is_episode(entry) {
                            continue;
                        }
                        if let Some(song) = wire::episode(entry) {
                            if seen.insert(song.id.clone()) {
                                songs.push(song);
                            }
                        }
                    }
                }
                // The artist endpoint answers the query when it names an
                // artist (its mixes, its podcasts). Arbitrary queries error
                // or come back empty: ignored silently, search stands.
                // Videos and `top` stay unmapped in v1.
                let artist_v = c.artist(&query).ok();
                if let Some(av) = &artist_v {
                    merge_songs(&mut songs, &mut seen, av.get("mp3s"));
                }
                let mut seen_shows: HashSet<String> = HashSet::new();
                let mut shows: Vec<nori_plugin_sdk::types::Playlist> = Vec::new();
                collect_shows(v.get("shows"), &mut seen_shows, &mut shows);
                collect_shows(v.get("podcasts"), &mut seen_shows, &mut shows);
                if let Some(av) = &artist_v {
                    collect_shows(av.get("podcasts"), &mut seen_shows, &mut shows);
                }
                // Cache episodes by show permlink so the playlist page can
                // resolve them without re-searching.
                if let Some(arr) = v.get("podcasts").and_then(|a| a.as_array()) {
                    let mut by_show: HashMap<String, Vec<Value>> = HashMap::new();
                    let mut seen_entries: HashSet<String> = HashSet::new();
                    for entry in arr {
                        if !is_episode(entry) || skip_duplicate_episode(entry, &mut seen_entries) {
                            continue;
                        }
                        if let Some(perm) = entry
                            .get("show_permlink")
                            .and_then(|s| s.as_str())
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                        {
                            by_show.entry(perm).or_default().push(entry.clone());
                        }
                    }
                    for (perm, entries) in by_show {
                        self.cache_episodes(perm.as_str(), entries);
                    }
                }
                let mut seen_albums: HashSet<String> = HashSet::new();
                // Search album entries are song-shaped; keep one record per album.
                let albums: Vec<nori_plugin_sdk::types::Album> = v
                    .get("albums")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(wire::album)
                            .filter(|a| !a.name.is_empty() && seen_albums.insert(a.id.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let artists: Vec<nori_plugin_sdk::types::Artist> = search_artists(&v);
                let mut playlists: Vec<nori_plugin_sdk::types::Playlist> = v
                    .get("playlists")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(wire::playlist).collect())
                    .unwrap_or_default();
                playlists.extend(shows);
                Ok(provider::Page::Found(Found {
                    songs,
                    albums,
                    artists,
                    playlists,
                }))
            }
            provider::Request::Song(id) => {
                let mut c = self.anon();
                // Episodes answer at their own endpoint: song and podcast
                // ids collide numerically (see `naming::POD_PREFIX`).
                let pod = naming::is_pod(&id);
                let numeric = naming::rj_id(&id).to_string();
                let v = if pod {
                    c.podcast(&numeric)?
                } else {
                    c.song(&numeric)?
                };
                if let Some((url, _)) = stream_url(&v) {
                    self.streams.insert(id.clone(), url);
                }
                let record = if pod {
                    wire::episode(&v)
                } else {
                    wire::song(&v)
                };
                match record {
                    Some(s) => Ok(provider::Page::OneSong(Some(s))),
                    None => Ok(provider::Page::None),
                }
            }
            provider::Request::Album(id) => {
                // Albums read from RJ My Music carry their library item id.
                // RJ resolves that id with album=1; ordinary track ids keep
                // the original mp3?id lookup below.
                if let Some(library_id) = id.strip_prefix(naming::LIBRARY_ALBUM_PREFIX) {
                    let mut c = self.anon();
                    let v = c.song_album(library_id)?;
                    let tracks = v.get("album_tracks").and_then(|t| t.as_array()).cloned();
                    let songs: Vec<nori_plugin_sdk::types::Song> = match tracks {
                        Some(tracks) => tracks.iter().filter_map(wire::song).collect(),
                        None => Vec::new(),
                    };
                    let mut album = wire::library_album(&v, library_id).ok_or_else(|| Error {
                        kind: ErrorKind::NotFound,
                        detail: "album not found".into(),
                    })?;
                    // Catalog album pages now carry library album ids too, so
                    // the heart must reflect actual My Music membership rather
                    // than assuming every such id is saved.
                    let saved = self
                        .library_response()
                        .ok()
                        .is_some_and(|v| wire::library_has_item(v, library_id, "album"));
                    album.id = id;
                    album.starred = saved;
                    return Ok(provider::Page::Album(AlbumPage { album, songs }));
                }
                // A show album id ("show-<permlink>") comes from a podcast
                // episode's album_id. Resolve the show and return its
                // episodes as an album page so "go to album" works.
                if let Some(permlink) = id.strip_prefix(naming::SHOW_ALBUM_PREFIX) {
                    let (resolved, show_entry) = self.resolve_show(permlink);
                    let songs: Vec<nori_plugin_sdk::types::Song> =
                        resolved.iter().filter_map(wire::episode).collect();
                    // Build the album from the show's newest episode for
                    // artwork/artist, falling back to the permlink name.
                    let first = resolved.first();
                    let cover = first
                        .and_then(|e| e.get("photo_large").or_else(|| e.get("photo")))
                        .and_then(|p| p.as_str())
                        .map(|s| s.to_string());
                    let artist = first
                        .and_then(|e| e.get("podcast_artist"))
                        .and_then(|a| a.as_str())
                        .map(|s| naming::pretty_artist(s.trim()))
                        .unwrap_or_default();
                    let name = show_entry
                        .as_ref()
                        .and_then(|e| e.get("show_title").or_else(|| e.get("name")))
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| naming::cap(&permlink.replace('-', " ")));
                    let album = nori_plugin_sdk::types::Album {
                        id: id.clone(),
                        name,
                        artist,
                        artist_id: None,
                        cover,
                        song_count: songs.len() as u32,
                        duration: 0,
                        year: 0,
                        released: None,
                        kind: None,
                        genre: None,
                        starred: false,
                        external: false,
                    };
                    return Ok(provider::Page::Album(AlbumPage { album, songs }));
                }
                let mut c = self.anon();
                let v = c.song(&id)?;
                let tracks = v.get("album_tracks").and_then(|t| t.as_array()).cloned();
                // A track lookup names its album as a bare string, so the page
                // would carry the track id, which RJ never saves. The album
                // dict on the tracks is RJ's library album item, and only that
                // id lets the heart read and write the real My Music save.
                let wrapper = wire::album_dict_id(&v);
                let page_id = match &wrapper {
                    Some(item) => format!("{}{item}", naming::LIBRARY_ALBUM_PREFIX),
                    None => id.clone(),
                };
                let saved = match &wrapper {
                    Some(item) => self
                        .library_response()
                        .ok()
                        .is_some_and(|lv| wire::library_has_item(lv, item, "album")),
                    None => false,
                };
                let songs: Vec<nori_plugin_sdk::types::Song> = tracks
                    .as_deref()
                    .map(|t| t.iter().filter_map(wire::song).collect())
                    .unwrap_or_default();
                match wire::album(&v) {
                    Some(mut album) => {
                        album.id = page_id;
                        album.starred = saved;
                        Ok(provider::Page::Album(AlbumPage { album, songs }))
                    }
                    // Not an album id and no album of its own: nothing to show.
                    None => Ok(provider::Page::None),
                }
            }
            provider::Request::Artist(name) => {
                let mut c = self.anon();
                let v = c.artist(&name)?;
                let photo = v
                    .get("photo")
                    .and_then(|p| p.as_str())
                    .map(|s| s.to_string());
                // The artist's album list is song-shaped; keep one record per album.
                let mut seen: HashSet<String> = HashSet::new();
                let albums: Vec<nori_plugin_sdk::types::Album> = v
                    .get("albums")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(wire::album)
                            .filter(|a| !a.name.is_empty() && seen.insert(album_key(a)))
                            .collect()
                    })
                    .unwrap_or_default();
                // The artist endpoint answers its whole song list in one
                // response; cap nothing (80 songs came back for Benyamin).
                // DJs carry their content in `podcasts` instead of `mp3s`:
                // include those episodes as songs so the artist page is not
                // empty for them.
                let mut top_songs: Vec<nori_plugin_sdk::types::Song> = v
                    .get("mp3s")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(wire::song).collect())
                    .unwrap_or_default();
                let mut seen_song_ids: HashSet<String> =
                    top_songs.iter().map(|s| s.id.clone()).collect();
                if let Some(arr) = v.get("podcasts").and_then(|a| a.as_array()) {
                    for entry in arr {
                        if !is_episode(entry) {
                            continue;
                        }
                        if let Some(song) = wire::episode(entry) {
                            if seen_song_ids.insert(song.id.clone()) {
                                top_songs.push(song);
                            }
                        }
                    }
                }
                let artist = wire::artist(&name, photo.as_deref(), Some(albums.len() as u32));
                Ok(provider::Page::Artist(ArtistPage {
                    artist,
                    albums,
                    top_songs,
                }))
            }
            provider::Request::ArtistAbout(_) => Ok(provider::Page::None),
            provider::Request::Playlists => {
                let c = self.authed()?;
                let v = c.playlists_dash()?;
                let my = v.get("mp3s").and_then(|m| m.get("myplaylists")).cloned();
                let mut playlists: Vec<nori_plugin_sdk::types::Playlist> = my
                    .and_then(|a| a.as_array().cloned())
                    .map(|arr| arr.iter().filter_map(wire::playlist).collect())
                    .unwrap_or_default();
                for show in followed_show_playlists(self) {
                    if !playlists.iter().any(|p| p.id == show.id) {
                        playlists.push(show);
                    }
                }
                Ok(provider::Page::Playlists(playlists))
            }
            // Library Songs is RJ My Music, not just the heart-liked list.
            // Full library entries carry the records Nori needs; liked songs
            // remain the separate Favorites read below.
            provider::Request::Songs((count, offset)) => {
                let v = match self.library_response() {
                    Ok(v) => v,
                    Err(e) if matches!(e.kind, ErrorKind::Unauthorized) => {
                        return Ok(provider::Page::Songs(Vec::new()));
                    }
                    Err(e) => return Err(e),
                };
                let songs = wire::library_songs(v);
                let page = songs
                    .into_iter()
                    .skip(offset as usize)
                    .take(count as usize)
                    .collect();
                Ok(provider::Page::Songs(page))
            }
            provider::Request::Starred => {
                let (liked, artists): (Vec<Value>, Vec<nori_plugin_sdk::types::Artist>) = {
                    let c = self.authed()?;
                    let mut liked = c.liked()?;
                    liked.extend(c.liked_podcasts().unwrap_or_default());
                    let artists = c
                        .artists_followed_list()
                        .ok()
                        .map(|v| {
                            let mut artists = search_artists(&v);
                            for artist in &mut artists {
                                artist.starred = true;
                            }
                            artists
                        })
                        .unwrap_or_default();
                    (liked, artists)
                };
                let playlists = followed_show_playlists(self);
                Ok(provider::Page::Found(Found {
                    songs: liked_songs(&liked),
                    // Saved albums belong to Library → Albums, not Favorites:
                    // RJ has no separate album Like/Follow state.
                    albums: Vec::new(),
                    artists,
                    playlists,
                }))
            }
            provider::Request::Artists => {
                let c = self.authed()?;
                let v = c.artists_followed_list()?;
                let mut artists: Vec<nori_plugin_sdk::types::Artist> = search_artists(&v);
                // Every artist in this endpoint is followed by the account.
                for artist in &mut artists {
                    artist.starred = true;
                }
                Ok(provider::Page::Artists(artists))
            }
            provider::Request::Albums((sort, count, offset)) => {
                // A signed-in RJ library has its own Albums section: show the
                // saved albums, not the whole public catalog. Guests keep the
                // browse fallback below.
                match self.library_response() {
                    Ok(v) => {
                        let mut albums = wire::library_albums(v);
                        order_albums(&mut albums, &sort);
                        let albums = albums
                            .into_iter()
                            .skip(offset as usize)
                            .take(count as usize)
                            .collect();
                        return Ok(provider::Page::Albums(albums));
                    }
                    Err(e) if matches!(e.kind, ErrorKind::Unauthorized) => {}
                    Err(e) => return Err(e),
                }
                let mut c = self.anon();
                // Walk whole browse pages from the offset's page, up to ten:
                // items live across page boundaries, so one page loses them.
                let start = (offset / 20) + 1;
                let mut seen: HashSet<String> = HashSet::new();
                let mut albums: Vec<nori_plugin_sdk::types::Album> = Vec::new();
                for page in start..start + 10 {
                    let items = match c.browse("mp3s", "albums", page) {
                        Ok(items) => items,
                        Err(_) => break,
                    };
                    albums.extend(
                        items
                            .iter()
                            .filter_map(wire::album)
                            .filter(|a| !a.name.is_empty() && seen.insert(album_key(a))),
                    );
                    if items.len() < 20 || albums.len() >= offset as usize + count as usize {
                        break;
                    }
                }
                order_albums(&mut albums, &sort);
                let albums: Vec<nori_plugin_sdk::types::Album> = albums
                    .into_iter()
                    .skip(offset as usize)
                    .take(count as usize)
                    .collect();
                Ok(provider::Page::Albums(albums))
            }
            provider::Request::Playlist(id) => {
                if let Some(permlink) = id.strip_prefix(SHOW_PREFIX) {
                    // A show is a playlist in Nori's vocabulary. The search
                    // endpoint's rolling window answers fast and reliably;
                    // the show page sits behind a Cloudflare challenge plain
                    // HTTP clients never pass, so it is only a fallback.
                    // Resolved shows are cached for this instance's lifetime.
                    // The first song is the newest episode, so playing a show
                    // plays the newest episode.
                    #[allow(unused_variables)]
                    let started = std::time::Instant::now();
                    let (resolved, show_entry) = self.resolve_show(permlink);
                    #[allow(unused_variables, unused_mut)]
                    let mut c = self.anon();
                    #[cfg(not(test))]
                    log::write(
                        log::Level::Info,
                        &format!(
                            "show {permlink}: {} episode(s) in {}ms",
                            resolved.len(),
                            started.elapsed().as_millis()
                        ),
                    );
                    let mut songs: Vec<nori_plugin_sdk::types::Song> =
                        resolved.iter().filter_map(wire::episode).collect();
                    // The search's own show entry carries the real title,
                    // owner and artwork; the synthetic record only as fallback.
                    let mut playlist =
                        show_entry
                            .as_ref()
                            .and_then(show_playlist)
                            .unwrap_or_else(|| nori_plugin_sdk::types::Playlist {
                                id: format!("{SHOW_PREFIX}{permlink}"),
                                name: naming::cap(&permlink.replace('-', " ")),
                                comment: None,
                                owner: None,
                                song_count: None,
                                duration: 0,
                                cover: None,
                                starred: None,
                            });
                    playlist.id = id.to_string();
                    if playlist.cover.is_none() || playlist.owner.is_none() {
                        let (cover, owner) = episode_artwork(&resolved);
                        if playlist.cover.is_none() {
                            playlist.cover = cover;
                        }
                        if playlist.owner.is_none() {
                            playlist.owner = owner;
                        }
                    }
                    // Preserve `followers.following` from the show response when
                    // it is present. If the response has no follow state, use the
                    // followed-shows endpoint as a fallback for signed-in profiles.
                    if playlist.starred.is_none() {
                        if let Some(followed) = show_follow_state(self, permlink) {
                            playlist.starred = Some(followed);
                        }
                    }
                    // Always sort newest-first by episode id.
                    songs.sort_by(|a, b| {
                        naming::rj_id(&b.id)
                            .parse::<u64>()
                            .unwrap_or(0)
                            .cmp(&naming::rj_id(&a.id).parse::<u64>().unwrap_or(0))
                    });
                    // The resolved list is complete, so set the metadata before
                    // the progressive initial page as well as the final page.
                    // Landing cards still leave song_count unknown: their
                    // rolling browse window is not the show's full episode count.
                    playlist.song_count = Some(songs.len() as u32);
                    playlist.duration = songs
                        .iter()
                        .fold(0u32, |total, song| total.saturating_add(song.duration));
                    // Show a small initial page, then return the complete
                    // episode list supplied by podcast_show. No ID probing.
                    #[cfg(not(test))]
                    {
                        let initial_songs: Vec<nori_plugin_sdk::types::Song> =
                            songs.iter().take(10).cloned().collect();
                        let initial = playlist_page(&playlist, initial_songs);
                        nori_plugin_sdk::parts::show_playlist(&initial);
                    }
                    return Ok(provider::Page::Playlist(PlaylistPage { playlist, songs }));
                }
                if let Some(episode) = id.strip_prefix(PODCAST_PREFIX) {
                    let mut c = self.anon();
                    let v = c.podcast(naming::rj_id(episode))?;
                    // One episode normally; an array would be a fuller answer.
                    let items: Vec<Value> = match v {
                        Value::Array(a) => a,
                        _ => vec![v],
                    };
                    let songs: Vec<nori_plugin_sdk::types::Song> =
                        items.iter().filter_map(wire::episode).collect();
                    return match items.iter().find_map(show_playlist) {
                        Some(mut playlist) => {
                            playlist.id = id;
                            playlist.song_count = Some(songs.len() as u32);
                            Ok(provider::Page::Playlist(PlaylistPage { playlist, songs }))
                        }
                        None => Ok(provider::Page::None),
                    };
                }
                let mut c = self.anon();
                let v = c.playlist(&id)?;
                let playlist = wire::playlist(&v).ok_or_else(|| Error {
                    kind: ErrorKind::NotFound,
                    detail: "playlist not found".into(),
                })?;
                let songs = songs_of(v.get("items"));
                Ok(provider::Page::Playlist(PlaylistPage { playlist, songs }))
            }
            provider::Request::SimilarSongs(..) => Ok(provider::Page::None),
        }
    }

    fn write(&mut self, change: provider::Change) -> Result<(), Error> {
        // Any star/follow/write can change My Music. Drop the shared response
        // before the early-return write paths so the next library read refetches.
        self.library = None;
        // An album star names RJ's library album item, but an older record may
        // name the album by a track instead, so resolve it here, while `self`
        // may still read the track's detail.
        //
        // RJ fans an album save out to the album's songs, and leaves them behind
        // when the album is removed. Compare what My Music held before the save
        // with what it holds after, so only rows this very save created are
        // taken back; a read that fails means no cleanup at all.
        let (album_item, album_before) = match &change {
            provider::Change::Star((provider::StarKind::Album, id, on)) => {
                let item = self.album_item(id)?;
                let before = if *on {
                    self.anon().library_full().ok().map(|v| {
                        wire::library_wrapper_ids(&v, "mp3")
                            .into_iter()
                            .collect::<HashSet<String>>()
                    })
                } else {
                    None
                };
                (Some(item), before)
            }
            _ => (None, None),
        };
        let c = self.authed()?;
        match change {
            provider::Change::Star((kind, id, on)) => match kind {
                provider::StarKind::Song => {
                    // Set the like state directly (vote=5 sets, remove=1
                    // removes). Best effort: RJ's session endpoints only
                    // authenticate browser-stack requests (probed), so an
                    // account like often does not land; a star that does not
                    // land says Unsupported and nori keeps the favorite on
                    // this device instead — never a failure for the listener.
                    let pod = naming::is_pod(&id);
                    let vote_kind = if pod { "podcast" } else { "mp3" };
                    let song_id = naming::rj_id(&id).to_string();
                    if !on {
                        // Unliking is best effort: an already-unliked song
                        // answers success:false, which is fine.
                        let _ = c.vote_set(&song_id, vote_kind, false);
                        return Ok(());
                    }
                    match c.vote_set(&song_id, vote_kind, true) {
                        Ok(v) if v.get("success").and_then(|s| s.as_bool()) == Some(true) => {
                            // RJ accepted the like. `mp3s_liked` can be eventually
                            // consistent, so do not require an immediate read-back;
                            // Nori will refresh Favorites from the account list.
                            Ok(())
                        }
                        _ => Err(Error {
                            kind: ErrorKind::Unsupported,
                            detail: "Radio Javan could not save this like".into(),
                        }),
                    }
                }
                provider::StarKind::Artist => c.follow_artist(&id, on),
                provider::StarKind::Playlist => {
                    if let Some(permlink) = id.strip_prefix(SHOW_PREFIX) {
                        c.follow_show(permlink, on)
                    } else {
                        c.follow_playlist(&id, on)
                    }
                }
                provider::StarKind::Album => {
                    // RJ's album "favorite" is the explicit My Music save, so
                    // send RJ's library album item id (an older record may name
                    // the album by a track). When RJ will not take it, answer a
                    // plain refusal: `Unsupported` would make nori keep the
                    // album as a device favorite, which then shows among
                    // Favorites though nothing was saved to Radio Javan.
                    let library_id = album_item.unwrap_or_default();
                    let v = c.library_set(&library_id, "album", on)?;
                    let saved = v
                        .get("items")
                        .and_then(|i| i.as_array())
                        .is_some_and(|items| !items.is_empty());
                    if saved && on {
                        // Undo RJ's fan-out, taking back only what this save
                        // created: a song My Music did not hold before and that
                        // belongs to this album. Missing either proof, or the
                        // before/after read, and nothing is removed at all.
                        if let Some(before) = album_before {
                            let own: HashSet<String> = c
                                .song_album(&library_id)
                                .ok()
                                .map(|d| wire::album_track_ids(&d).into_iter().collect())
                                .unwrap_or_default();
                            let added: Vec<String> = c
                                .library_full()
                                .ok()
                                .map(|v| wire::library_wrapper_ids(&v, "mp3"))
                                .unwrap_or_default()
                                .into_iter()
                                .filter(|id| !before.contains(id) && own.contains(id))
                                .collect();
                            if !added.is_empty() {
                                if let Err(e) = c.library_remove_all(&added, "mp3") {
                                    log::write(
                                        log::Level::Info,
                                        &format!(
                                            "RJ album {} added {} songs; nori could not take them back: {}",
                                            library_id,
                                            added.len(),
                                            e.detail
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    if saved || !on {
                        Ok(())
                    } else {
                        Err(Error {
                            kind: ErrorKind::Refused,
                            detail: "Radio Javan could not save this album".into(),
                        })
                    }
                }
            },
            // RJ accepts an empty playlist. When Nori supplies songs, create
            // with the first one and append the rest through the normal write.
            provider::Change::CreatePlaylist((name, ids)) => {
                let (first, rest) = match ids.split_first() {
                    Some(parts) => parts,
                    None => {
                        c.create_playlist(&name, None)?;
                        return Ok(());
                    }
                };
                let new_id = c.create_playlist(&name, Some(naming::rj_id(first)))?;
                for song in rest {
                    c.add_to_playlist(&new_id, naming::rj_id(song))?;
                }
                Ok(())
            }
            provider::Change::AddToPlaylist((playlist_id, ids)) => {
                // Check membership first, as the library does.
                let detail = c.playlist(&playlist_id)?;
                let have: HashSet<String> = detail
                    .get("items")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|i| i.get("id"))
                            .filter_map(|i| match i {
                                Value::Number(n) => Some(n.to_string()),
                                Value::String(s) => Some(s.clone()),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for song in ids {
                    // The playlist answers RJ ids; record ids are composite.
                    let song_id = naming::rj_id(&song);
                    if !have.contains(song_id) {
                        c.add_to_playlist(&playlist_id, song_id)?;
                    }
                }
                Ok(())
            }
            provider::Change::RemoveFromPlaylist((playlist_id, index)) => {
                let detail = c.playlist(&playlist_id)?;
                let item = detail
                    .get("items")
                    .and_then(|a| a.as_array())
                    .and_then(|arr| arr.get(index as usize))
                    .and_then(|i| i.get("item"))
                    .map(|i| match i {
                        Value::Number(n) => n.to_string(),
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .ok_or_else(|| Error {
                        kind: ErrorKind::NotFound,
                        detail: "playlist entry not found".into(),
                    })?;
                c.remove_playlist_item(&playlist_id, &item)
            }
            provider::Change::RenamePlaylist((playlist_id, name)) => {
                c.rename_playlist(&playlist_id, &name)
            }
            provider::Change::DeletePlaylist(playlist_id) => c.remove_playlist(&playlist_id),
            // RJ has no scrobbling.
            provider::Change::Scrobble(..) => Ok(()),
        }
    }

    fn source(
        &mut self,
        id: String,
        _: Option<u32>,
        _: provider::StreamUse,
    ) -> Result<provider::StreamSource, Error> {
        if let Some(url) = self.streams.get(&id) {
            return Ok(provider::StreamSource {
                url: url.clone(),
                length: None,
                part: None,
            });
        }
        // Episodes answer at their own endpoint: song and podcast ids
        // collide numerically (see `naming::POD_PREFIX`).
        let podcast = naming::is_pod(&id) || id.starts_with(PODCAST_PREFIX);
        let item = id
            .strip_prefix(naming::POD_PREFIX)
            .or_else(|| id.strip_prefix(PODCAST_PREFIX))
            .unwrap_or(id.as_str())
            .to_string();
        // Record ids are composite; the RJ endpoints want the numeric id.
        let numeric = naming::rj_id(&item).to_string();
        let mut c = self.anon();
        let v = if podcast {
            c.podcast(&numeric)?
        } else {
            c.song(&numeric)?
        };
        let (url, _) = stream_url(&v).ok_or_else(|| Error {
            kind: ErrorKind::NotFound,
            detail: "no media link".into(),
        })?;
        self.streams.insert(id, url.clone());
        Ok(provider::StreamSource {
            url,
            length: None,
            part: None,
        })
    }

    /// The stream refused its last URL: resolve anew next time.
    fn refused(&mut self, id: String) {
        self.streams.remove(&id);
    }

    fn account(&mut self) -> Option<provider::AccountState> {
        if self.email.is_empty() {
            return None;
        }
        if self.ended {
            return Some(provider::AccountState::Ended);
        }
        if self.signed_in {
            return Some(provider::AccountState::SignedIn);
        }
        Some(provider::AccountState::SignedOut)
    }

    fn reminds(&mut self) -> bool {
        self.ended
    }

    fn stop_reminding(&mut self) {
        self.ended = false;
    }

    fn sign_out(&mut self) {
        if let Some(c) = self.client.as_mut() {
            let _ = c.logout();
        }
        self.client = None;
        self.signed_in = false;
        self.ended = false;
        self.streams.clear();
        self.library = None;
    }

    fn account_picture(&mut self) -> Option<String> {
        let c = self.client.as_mut()?;
        c.own_profile()
            .ok()?
            .get("photo")
            .and_then(|p| p.as_str())
            .map(|s| s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_keeps_latest_episode_when_show_shares_its_id() {
        let show = serde_json::json!({
            "id": 5564, "title": "Del", "type": "podcast",
            "show_permlink": "Del", "permlink": "Del",
            "created_at": "2026-12-09T11:30:00-05:00",
        });
        let latest = serde_json::json!({
            "id": 5564, "title": "Del 6", "type": "podcast",
            "show_permlink": "Del", "permlink": "Del-6",
            "created_at": "2026-12-09T11:30:00-05:00",
        });
        let older = serde_json::json!({
            "id": 5211, "title": "Del 5", "type": "podcast",
            "show_permlink": "Del", "permlink": "Del-5",
            "created_at": "2025-12-16T00:00:00-05:00",
        });
        let mut seen = HashSet::new();
        assert!(!skip_duplicate_episode(&show, &mut seen));
        assert!(!skip_duplicate_episode(&latest, &mut seen));
        assert!(skip_duplicate_episode(&latest, &mut seen));
        assert!(!skip_duplicate_episode(&older, &mut seen));
        assert_eq!(
            newest_episode_title(&[show, older, latest]).as_deref(),
            Some("Del 6")
        );
    }

    #[test]
    fn album_write_ids_name_rjs_album_item_or_refuse() {
        // A record built from a library response already names RJ's album item.
        let p = NoriRj::default();
        assert_eq!(
            p.album_item("library-album-4604").ok().as_deref(),
            Some("4604")
        );
        // A reference with no numeric id at all (a podcast show, or nothing)
        // has no My Music album save. Refusing it keeps nori from quietly
        // storing a device favorite that Radio Javan never heard of.
        for id in ["show-Abo-Atash", ""] {
            assert!(
                matches!(
                    p.album_item(id),
                    Err(Error {
                        kind: ErrorKind::Refused,
                        ..
                    })
                ),
                "{id} has no album item"
            );
        }
    }

    #[test]
    fn a_show_opens_as_a_playlist_page() {
        // The show cache answers without a network round trip, so the playlist
        // page can be exercised on the host (fetch is a host import).
        let mut p = NoriRj {
            email: String::new(),
            password: String::new(),
            client: None,
            signed_in: false,
            ended: false,
            empty_adds: 0,
            streams: HashMap::new(),
            library: None,
            shows: HashMap::from([(
                "Abo-Atash".to_string(),
                vec![
                    serde_json::json!({
                        "id": 4449, "title": "Abo Atash 127", "podcast_artist": "DJ Taba",
                        "show_title": "Abo Atash", "show_permlink": "Abo-Atash",
                        "permlink": "Abo-Atash-127", "created_at": "2024-07-29",
                        "type": "podcast",
                    }),
                    serde_json::json!({
                        "id": 4134, "title": "Abo Atash 126", "podcast_artist": "DJ Taba",
                        "show_title": "Abo Atash", "show_permlink": "Abo-Atash",
                        "permlink": "Abo-Atash-126", "created_at": "2024-01-05",
                        "type": "podcast",
                    }),
                ],
            )]),
        };
        match p.read(provider::Request::Playlist("podcast-show-Abo-Atash".into())) {
            Ok(provider::Page::Playlist(page)) => {
                assert_eq!(page.playlist.id, "podcast-show-Abo-Atash");
                assert_eq!(page.playlist.song_count, Some(2));
                assert_eq!(page.songs.len(), 2);
                assert!(page
                    .songs
                    .iter()
                    .all(|s| s.album_id.as_deref() == Some("show-Abo-Atash")));
            }
            Ok(other) => panic!("expected a show playlist page, got {other:?}"),
            Err(e) => panic!("read failed: {e:?}"),
        }
    }

    #[test]
    fn saved_albums_are_not_favorites() {
        let v = serde_json::json!({
            "items": [{
                "item_type": "album",
                "item_id": 155,
                "item": {
                    "album_name": "Ahay Mardome Donya",
                    "artist": "Dariush",
                    "album_tracks": []
                }
            }]
        });
        let mut albums = crate::wire::library_albums(&v);
        assert_eq!(
            albums.len(),
            1,
            "library mapping still finds the saved album"
        );
        order_albums(&mut albums, &provider::AlbumSort::Starred);
        assert!(
            albums.is_empty(),
            "RJ albums have no separate Favorite state"
        );
    }

    #[test]
    fn library_sections_carry_albums() {
        // Library "All" builds its shelves from rules.sections in order:
        // albums must be offered, so the page is not only playlists.
        let mut p = NoriRj::default();
        let rules = p
            .rules(
                provider::Profile {
                    id: "x".into(),
                    name: String::new(),
                    address: String::new(),
                    user: "u".into(),
                    password: String::new(),
                    api_key: String::new(),
                },
                false,
            )
            .expect("rules");
        let sections = rules.sections;
        assert!(sections.contains(&provider::LibrarySection::Albums));
        assert!(sections.contains(&provider::LibrarySection::Songs));
        assert!(sections.contains(&provider::LibrarySection::Playlists));
    }
}
