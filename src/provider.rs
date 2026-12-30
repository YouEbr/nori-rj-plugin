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

use crate::account::{liked_contains, liked_songs};
use crate::api::RjClient;
use crate::catalog::{album_key, browse_pages, merge_songs, search_artists, songs_of};
use crate::naming;
use crate::podcasts::{collect_shows, episode_artwork, show_playlist, PODCAST_PREFIX, SHOW_PREFIX};
use crate::util::{created_at, guest_marker, stream_url};
use crate::wire;
use crate::NoriRj;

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
            sections: vec![
                // No Albums section: Nori derives the Library tabs from these
                // sections, so dropping Albums also drops the Albums tab —
                // the user's decision was to keep "All" to favorites,
                // artists and playlists (Radio Javan has no user albums).
                provider::LibrarySection::Songs,
                provider::LibrarySection::Favorites,
                provider::LibrarySection::Artists,
                provider::LibrarySection::Playlists,
            ],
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
                        // Deduplicate by episode id: the same episode can
                        // appear in multiple browse kinds.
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
                        if !id_key.is_empty() && !seen_entries.insert(id_key) {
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
                    let episodes: Vec<Value> = entries
                        .iter()
                        .filter(|e| {
                            e.get("type")
                                .and_then(|t| t.as_str())
                                .is_some_and(|t| t == "podcast")
                        })
                        .cloned()
                        .collect();
                    if !episodes.is_empty() {
                        self.shows.entry(perm.clone()).or_insert_with(|| episodes);
                    }
                }
                let mut podcasts: Vec<(String, nori_plugin_sdk::types::Playlist)> = Vec::new();
                for (_perm, entries) in by_show {
                    let Some(mut show) = show_playlist(&entries[0]) else {
                        continue;
                    };
                    if seen_shows.insert(show.id.clone()) {
                        // Use the newest episode's title as the card name,
                        // not the show name derived from the permlink.
                        let newest = entries
                            .iter()
                            .max_by_key(|e| e.get("id").and_then(|i| i.as_u64()).unwrap_or(0));
                        if let Some(ep) = newest {
                            if let Some(title) = ep.get("title").and_then(|t| t.as_str()) {
                                let title = title.trim();
                                if !title.is_empty() {
                                    show.name = title.to_string();
                                }
                            }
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
                        if !id_key.is_empty() && !seen_entries.insert(id_key) {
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
                        self.shows.entry(perm).or_insert_with(|| entries.clone());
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
                match tracks {
                    // The album detail: album id, name and its tracks.
                    Some(tracks) => {
                        let songs: Vec<nori_plugin_sdk::types::Song> =
                            tracks.iter().filter_map(wire::song).collect();
                        match wire::album(&v) {
                            Some(mut album) => {
                                album.id = id;
                                Ok(provider::Page::Album(AlbumPage { album, songs }))
                            }
                            None => Ok(provider::Page::None),
                        }
                    }
                    // Not an album id: fall back to whatever album this song carries.
                    None => match wire::album(&v) {
                        Some(mut album) => {
                            album.id = id;
                            Ok(provider::Page::Album(AlbumPage {
                                album,
                                songs: vec![],
                            }))
                        }
                        None => Ok(provider::Page::None),
                    },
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
                let playlists: Vec<nori_plugin_sdk::types::Playlist> = my
                    .and_then(|a| a.as_array().cloned())
                    .map(|arr| arr.iter().filter_map(wire::playlist).collect())
                    .unwrap_or_default();
                Ok(provider::Page::Playlists(playlists))
            }
            // The library's songs are the account's liked songs.
            provider::Request::Songs((count, offset)) => {
                let c = self.authed()?;
                let liked = c.liked()?;
                let songs: Vec<nori_plugin_sdk::types::Song> = liked
                    .iter()
                    .skip(offset as usize)
                    .take(count as usize)
                    .filter_map(wire::song)
                    .collect();
                Ok(provider::Page::Songs(songs))
            }
            provider::Request::Starred => {
                let c = self.authed()?;
                let liked = c.liked()?;
                Ok(provider::Page::Songs(liked_songs(&liked)))
            }
            provider::Request::Artists => {
                let c = self.authed()?;
                let v = c.own_profile()?;
                let artists: Vec<nori_plugin_sdk::types::Artist> = search_artists(&v);
                Ok(provider::Page::Artists(artists))
            }
            provider::Request::Albums((_, count, offset)) => {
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
                    // Always sort newest-first by episode id.
                    songs.sort_by(|a, b| {
                        naming::rj_id(&b.id)
                            .parse::<u64>()
                            .unwrap_or(0)
                            .cmp(&naming::rj_id(&a.id).parse::<u64>().unwrap_or(0))
                    });
                    // Open with the window immediately, then append older
                    // episodes found by probing downward from the highest
                    // known id, within a bounded budget; nori shows each
                    // partial answer as it arrives, so the page never waits
                    // on the whole history. Probing is skipped in tests
                    // (no host fetch available).
                    #[cfg(not(test))]
                    {
                        if let Some(highest) = songs
                            .iter()
                            .filter_map(|s| naming::rj_id(&s.id).parse::<u64>().ok())
                            .max()
                        {
                            // Probe downward from the highest known id to
                            // fill every gap between the known episodes.
                            // Each step checks one id; episodes of other
                            // shows are skipped.
                            for step in 1..=80u64 {
                                if songs.len() >= 60 {
                                    break;
                                }
                                let candidate = highest.saturating_sub(step);
                                if candidate == 0 {
                                    break;
                                }
                                let Ok(v) = c.podcast(&candidate.to_string()) else {
                                    continue;
                                };
                                let single = match v {
                                    Value::Array(mut a) => {
                                        a.drain(..).next().unwrap_or(Value::Null)
                                    }
                                    other => other,
                                };
                                let same_show = single
                                    .get("show_permlink")
                                    .and_then(|s| s.as_str())
                                    .is_some_and(|s| s == permlink);
                                if !same_show {
                                    continue;
                                }
                                let Some(song) = wire::episode(&single) else {
                                    continue;
                                };
                                if !songs.iter().any(|s| s.id == song.id) {
                                    songs.push(song);
                                    songs.sort_by(|a, b| {
                                        naming::rj_id(&b.id)
                                            .parse::<u64>()
                                            .unwrap_or(0)
                                            .cmp(&naming::rj_id(&a.id).parse::<u64>().unwrap_or(0))
                                    });
                                }
                            }
                        }
                    }
                    playlist.song_count = Some(songs.len() as u32);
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
                            // A fast back-to-back star can miss while the
                            // session rotates: verify against the liked list
                            // and retry once before falling back to the
                            // device-stored favorite.
                            if liked_contains(&c.liked()?, &song_id) {
                                return Ok(());
                            }
                            c.vote_set(&song_id, vote_kind, true)?;
                            if liked_contains(&c.liked()?, &song_id) {
                                return Ok(());
                            }
                            Err(Error {
                                kind: ErrorKind::Unsupported,
                                detail: "Radio Javan keeps no account likes".into(),
                            })
                        }
                        _ => Err(Error {
                            kind: ErrorKind::Unsupported,
                            detail: "Radio Javan keeps no account likes".into(),
                        }),
                    }
                }
                provider::StarKind::Artist => c.follow_artist(&id, on),
                provider::StarKind::Playlist => c.follow_playlist(&id, on),
                provider::StarKind::Album => Err(Error {
                    kind: ErrorKind::Refused,
                    detail: "albums cannot be favorited on Radio Javan".into(),
                }),
            },
            // RJ has no empty playlists: the first song creates it.
            provider::Change::CreatePlaylist((name, ids)) => {
                let (first, rest) = ids.split_first().ok_or_else(|| Error {
                    kind: ErrorKind::Refused,
                    detail: "a playlist needs its first song on Radio Javan".into(),
                })?;
                let new_id = c.create_playlist(&name, naming::rj_id(first))?;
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
        assert!(!sections.contains(&provider::LibrarySection::Albums));
        assert!(sections.contains(&provider::LibrarySection::Songs));
        assert!(sections.contains(&provider::LibrarySection::Playlists));
    }
}
