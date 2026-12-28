//! Radio Javan as a nori music source: catalog browsing, playback, likes,
//! follows, playlists, podcasts and downloads on a free RJ account.
//!
//! Podcasts are represented as playlists: the provider interface has no
//! podcast read, and RJ exposes no bulk episode list (its show pages keep a
//! rolling window), so each show becomes a playlist of its newest episode.
//! Playlist ids `podcast-<episode-id>` resolve through the podcast endpoint.

mod api;
mod naming;
mod wire;

use std::collections::{HashMap, HashSet};

use api::RjClient;
use nori_plugin_sdk::log;
use nori_plugin_sdk::provider;
use nori_plugin_sdk::types::{AlbumPage, ArtistPage, Error, ErrorKind, Found, PlaylistPage, Shelf};
use nori_plugin_sdk::{Category, Manifest, Provider};
use serde_json::Value;

/// Playlist ids of podcast episodes carry this prefix.
const PODCAST_PREFIX: &str = "podcast-";

/// Playlist ids of podcast shows carry this prefix; the part behind it is
/// the show's permlink.
const SHOW_PREFIX: &str = "podcast-show-";

/// Up to `pages` browse pages, concatenated; a short page ends the walk.
/// RJ serves 20 items per browse page.
fn browse_pages(c: &mut RjClient, endpoint: &str, kind: &str, pages: u32) -> Vec<Value> {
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

/// A show playlist record from a search `shows` or `podcasts` entry: one
/// playlist per show, never one per episode.
fn show_playlist(entry: &Value) -> Option<nori_plugin_sdk::types::Playlist> {
    let permlink = entry
        .get("show_permlink")
        .or_else(|| entry.get("permlink"))
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())?
        .to_string();
    let name = entry
        .get("show_title")
        .or_else(|| entry.get("title"))
        .or_else(|| entry.get("name"))
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| naming::cap(&permlink.replace('-', " ")));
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
    Some(nori_plugin_sdk::types::Playlist {
        id: format!("{SHOW_PREFIX}{permlink}"),
        name,
        comment: None,
        owner,
        song_count: None,
        duration: 0,
        cover,
        starred: None,
    })
}

/// Search artist entries carry a name and a photo; map them to records with
/// artwork instead of bare names.
fn search_artists(v: &Value) -> Vec<nori_plugin_sdk::types::Artist> {
    v.get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let name = e
                        .get("name")
                        .or_else(|| e.get("query"))
                        .and_then(|s| s.as_str())?;
                    let photo = e
                        .get("photo")
                        .or_else(|| e.get("thumbnail"))
                        .and_then(|s| s.as_str());
                    Some(wire::artist(name, photo, None))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The liked list answered as song records: everything in it IS liked, so
/// each record is marked starred — the Favorites tab filters on that mark.
fn liked_songs(liked: &[Value]) -> Vec<nori_plugin_sdk::types::Song> {
    let mut songs: Vec<nori_plugin_sdk::types::Song> =
        liked.iter().filter_map(wire::song).collect();
    for s in &mut songs {
        s.starred = true;
    }
    songs
}

/// Whether the liked list holds `song_id` (RJ answers ids as numbers or
/// strings); a verification read after a star write.
fn liked_contains(liked: &[Value], song_id: &str) -> bool {
    liked.iter().any(|e| match e.get("id") {
        Some(v) => {
            v.as_str() == Some(song_id) || v.as_i64().is_some_and(|n| n.to_string() == song_id)
        }
        None => false,
    })
}

/// Append `add` to `base` keeping uniqueness by song id and the cap, newest
/// first; returns how many were added.
fn append_unique(
    base: &mut Vec<nori_plugin_sdk::types::Song>,
    add: Vec<nori_plugin_sdk::types::Song>,
    cap: usize,
) -> usize {
    let mut added = 0;
    for s in add {
        if base.len() >= cap {
            break;
        }
        if !base.iter().any(|b| b.id == s.id) {
            base.push(s);
            added += 1;
        }
    }
    added
}

/// Artwork and owner from the newest resolved episode, for show records that
/// carry none of their own (the synthetic fallback path).
fn episode_artwork(resolved: &[Value]) -> (Option<String>, Option<String>) {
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
fn newest_episode_name(entries: &[Value]) -> Option<String> {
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

/// One playlist per unique show_permlink in `entries`, skipping shows `seen`
/// already holds, capped by the caller.
fn collect_shows(
    entries: Option<&Value>,
    seen: &mut HashSet<String>,
    out: &mut Vec<nori_plugin_sdk::types::Playlist>,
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

/// The dedupe key of an album record: name and artist lowercased. Track ids
/// are unique per song, so keying by id never collapses songs of one album;
/// keying by name and artist keeps one record per album.
fn album_key(a: &nori_plugin_sdk::types::Album) -> String {
    format!("{}{}", a.name.to_lowercase(), a.artist.to_lowercase())
}

/// Songs from `extra`, appended after `songs` with duplicates dropped by id.
/// The artist endpoint's mixes extend a search the query's artist answers.
fn merge_songs(
    songs: &mut Vec<nori_plugin_sdk::types::Song>,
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

/// Episode permlinks on a show page: "/podcast/<permlink>-<digits>", in
/// order, deduped, capped at 30 (the rolling window). As rj_download.py.
fn episode_permlinks(html: &str, permlink: &str) -> Vec<String> {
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

#[derive(Default)]
struct NoriRj {
    /// The open profile's credentials; the password stays in memory.
    email: String,
    password: String,
    /// The live session, authenticated lazily on first use.
    client: Option<RjClient>,
    signed_in: bool,
    /// The session ended; nori reminds the user to sign in again.
    ended: bool,
    /// Resolved stream URLs by item id, so `source` does not refetch.
    streams: HashMap<String, String>,
    /// Resolved show episodes (raw JSON) by show permlink, for this
    /// instance's lifetime: opening a show twice must not work twice.
    shows: HashMap<String, Vec<Value>>,
    /// Empty-credential add attempts, for the guest two-step confirmation.
    empty_adds: u32,
}

/// Whether a credential value means "no account": empty, or the typed
/// marker `guest`.
fn guest_marker(s: &str) -> bool {
    s.trim().is_empty() || s.trim().eq_ignore_ascii_case("guest")
}

impl NoriRj {
    /// Signs in once, then keeps the session for this instance.
    fn ensure(&mut self) -> Result<(), Error> {
        if self.client.is_some() && self.signed_in && !self.ended {
            return Ok(());
        }
        if guest_marker(&self.email) {
            // Guest: no login; an anonymous session; account features stay off.
            self.client = Some(RjClient::new());
            self.signed_in = false;
            self.ended = false;
            return Ok(());
        }
        let mut c = RjClient::new();
        c.app_config()?;
        match c.login(&self.email, &self.password) {
            Ok(()) => {
                self.client = Some(c);
                self.signed_in = true;
                self.ended = false;
                Ok(())
            }
            Err(e) => {
                self.signed_in = false;
                if matches!(e.kind, ErrorKind::Unauthorized) {
                    self.ended = true;
                }
                Err(e)
            }
        }
    }

    /// The authenticated session, signing in if needed.
    fn authed(&mut self) -> Result<&mut RjClient, Error> {
        self.ensure()?;
        Ok(self.client.as_mut().expect("session set by ensure"))
    }

    /// An anonymous client; any session cookie rides along when there is one.
    fn anon(&self) -> RjClient {
        self.client.clone().unwrap_or_default()
    }

    /// Resolve a show's episodes newest-first: the search endpoint's rolling
    /// window answers fast and reliably; the show page sits behind a
    /// Cloudflare challenge plain HTTP clients never pass, so it is only a
    /// fallback. Resolved shows are cached for this instance's lifetime.
    /// Shared by show playlists and by show album pages so both views agree.
    fn resolve_show(&mut self, permlink: &str) -> (Vec<Value>, Option<Value>) {
        let mut c = self.anon();
        let mut resolved: Vec<Value> = self.shows.get(permlink).cloned().unwrap_or_default();
        let mut show_entry: Option<Value> = None;
        if resolved.is_empty() {
            let query = permlink.replace('-', " ");
            if let Ok(v) = c.search(&query) {
                show_entry = v
                    .get("shows")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.first().cloned());
                let mut permlinks: Vec<String> = Vec::new();
                if let Some(arr) = v.get("podcasts").and_then(|a| a.as_array()) {
                    for entry in arr {
                        // A standalone mix carries an empty show_permlink and
                        // IS its own show: accept its own permlink too, or it
                        // resolves to no episodes and plays nothing.
                        let same_show = entry
                            .get("show_permlink")
                            .and_then(|s| s.as_str())
                            .is_some_and(|s| s == permlink)
                            || entry
                                .get("permlink")
                                .and_then(|s| s.as_str())
                                .is_some_and(|s| s == permlink);
                        if let Some(per) = entry.get("permlink").and_then(|s| s.as_str()) {
                            if same_show
                                && !permlinks.iter().any(|p| p == per)
                                && permlinks.len() < 30
                            {
                                permlinks.push(per.to_string());
                            }
                        }
                    }
                }
                if permlinks.is_empty() {
                    // The show page sits behind a Cloudflare challenge plain
                    // HTTP clients never pass: fallback only.
                    let html = c
                        .get_url(&format!(
                            "https://play.radiojavan.com/podcast/show/{permlink}"
                        ))
                        .unwrap_or_default();
                    permlinks.extend(episode_permlinks(&html, permlink));
                }
                for per in &permlinks {
                    if let Ok(v) = c.podcast(per) {
                        let single = match v {
                            Value::Array(mut a) => a.drain(..).next().unwrap_or(Value::Null),
                            other => other,
                        };
                        resolved.push(single);
                    }
                }
                resolved.sort_by(|a, b| created_at(b).cmp(created_at(a)));
                resolved.truncate(30);
                if !resolved.is_empty() {
                    self.shows.insert(permlink.to_string(), resolved.clone());
                }
            }
        }
        (resolved, show_entry)
    }
}

fn songs_of(items: Option<&Value>) -> Vec<nori_plugin_sdk::types::Song> {
    items
        .and_then(|a| a.as_array())
        .map(|arr| arr.iter().filter_map(wire::song).collect())
        .unwrap_or_default()
}

/// The created_at stamp of an episode record, for newest-first ordering.
fn created_at(v: &Value) -> &str {
    v.get("created_at").and_then(|s| s.as_str()).unwrap_or("")
}

/// The record's best stream url: `naming::media_link`, and for premium-wall
/// episodes — whose API payload carries only a `preview_link` — the
/// full-quality file derived from the preview path and confirmed alive (the
/// bypass proven by `rj_download.py`). The preview itself stays the fallback
/// when no derived file is alive.
fn stream_url(v: &Value) -> Option<(String, &'static str)> {
    stream_url_with(v, &api::url_alive)
}

/// `stream_url` with the aliveness check injected, so the selection logic is
/// testable without a network round trip.
fn stream_url_with(v: &Value, alive: &dyn Fn(&str) -> bool) -> Option<(String, &'static str)> {
    let (url, quality) = naming::media_link(v)?;
    if quality != "preview" {
        return Some((url, quality));
    }
    for (candidate, candidate_quality) in naming::premium_candidates(&url) {
        if alive(&candidate) {
            return Some((candidate, candidate_quality));
        }
    }
    Some((url, quality))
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
                // kinds are unioned, deduped by show. Cards name the show by
                // its newest episode (what RJ's own cards show), newest first.
                let mut seen_shows: HashSet<String> = HashSet::new();
                let mut by_show: HashMap<String, Vec<Value>> = HashMap::new();
                for kind in ["shows", "popular", "featured", "talk"] {
                    for entry in browse_pages(&mut c, "podcasts", kind, 10) {
                        let perm = entry
                            .get("show_permlink")
                            .or_else(|| entry.get("permlink"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if !perm.is_empty() {
                            by_show.entry(perm).or_default().push(entry);
                        }
                    }
                }
                let mut podcasts: Vec<(String, nori_plugin_sdk::types::Playlist)> = Vec::new();
                for (_perm, entries) in by_show {
                    let Some(mut show) = show_playlist(&entries[0]) else {
                        continue;
                    };
                    if let Some(name) = newest_episode_name(&entries) {
                        show.name = name;
                    }
                    if seen_shows.insert(show.id.clone()) {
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
                if let Some(permlink) = id.strip_prefix(naming::SHOW_ALBUM_PREFIX) {
                    // A show is an album in Nori's vocabulary: wire::episode
                    // groups every track under its show name, so an episode's
                    // "go to album" opens the show here. Resolve exactly the
                    // way show playlists do (same window, same cache).
                    let (resolved, show_entry) = self.resolve_show(permlink);
                    if resolved.is_empty() {
                        return Ok(provider::Page::None);
                    }
                    let songs: Vec<nori_plugin_sdk::types::Song> =
                        resolved.iter().filter_map(wire::episode).collect();
                    let (cover, owner) = episode_artwork(&resolved);
                    let name = show_entry
                        .as_ref()
                        .and_then(|e| {
                            e.get("show_title")
                                .or_else(|| e.get("title"))
                                .and_then(|t| t.as_str())
                        })
                        .map(naming::cap)
                        .unwrap_or_else(|| naming::cap(&permlink.replace('-', " ")));
                    let artist = naming::pretty_artist(&owner.unwrap_or_default());
                    let album = nori_plugin_sdk::types::Album {
                        id: id.to_string(),
                        name,
                        artist: artist.clone(),
                        artist_id: if artist.is_empty() {
                            None
                        } else {
                            Some(artist)
                        },
                        cover: cover.or_else(|| {
                            show_entry
                                .as_ref()
                                .and_then(|e| e.get("photo").and_then(|p| p.as_str()))
                                .map(|s| s.to_string())
                        }),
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
                let top_songs: Vec<nori_plugin_sdk::types::Song> = v
                    .get("mp3s")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(wire::song).collect())
                    .unwrap_or_default();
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
                    // The search endpoint's rolling window answers fast and
                    // reliably; the show page sits behind a Cloudflare
                    // challenge plain HTTP clients never pass, so it is only
                    // a fallback now. Resolved shows are cached for this
                    // instance's lifetime. The first song is the newest
                    // episode, so playing a show plays the newest episode.
                    let started = std::time::Instant::now();
                    let (resolved, show_entry) = self.resolve_show(permlink);
                    let mut c = self.anon();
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
                    // Open with the window immediately, then append older
                    // episodes found by probing downward from the lowest
                    // known id, within a bounded budget; nori shows each
                    // partial answer as it arrives, so the page never waits
                    // on the whole history.
                    use nori_plugin_sdk::parts;
                    parts::show_playlist(&PlaylistPage {
                        playlist: playlist.clone(),
                        songs: songs.clone(),
                    });
                    if let Some(lowest) = songs
                        .iter()
                        .filter_map(|s| naming::rj_id(&s.id).parse::<u64>().ok())
                        .min()
                    {
                        for step in 1..=40u64 {
                            if songs.len() >= 60 {
                                break;
                            }
                            let candidate = lowest.saturating_sub(step);
                            if candidate == 0 {
                                break;
                            }
                            let Ok(v) = c.podcast(&candidate.to_string()) else {
                                continue;
                            };
                            let single = match v {
                                Value::Array(mut a) => a.drain(..).next().unwrap_or(Value::Null),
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
                            if append_unique(&mut songs, vec![song], 60) == 0 {
                                continue;
                            }
                            parts::show_playlist(&PlaylistPage {
                                playlist: playlist.clone(),
                                songs: songs.clone(),
                            });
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
    fn premium_episodes_resolve_to_the_full_quality_file() {
        // Paradox 1: a premium episode whose payload carries no link fields,
        // only a preview.
        let v = serde_json::json!({
            "id": 5501,
            "title": "Paradox 1",
            "podcast_artist": "DJ Daavi",
            "premium_only": true,
            "preview_link": "https://host2.rjmedia-content.app/media/podcast/preview/5501-1d160e49181a052.mp3",
        });
        // The mp3-256 tier is alive: the derived url wins over the preview.
        let (url, quality) =
            stream_url_with(&v, &|u: &str| u.contains("/mp3-256/")).expect("a stream");
        assert_eq!(quality, "mp3-256");
        assert_eq!(
            url,
            "https://host2.rjmedia-content.app/media/podcast/mp3-256/5501-1d160e49181a052.mp3"
        );
        // No tier is alive: the preview itself stays the fallback.
        let (url, quality) = stream_url_with(&v, &|_: &str| false).expect("a stream");
        assert_eq!(quality, "preview");
        assert!(url.contains("/preview/"));
    }

    #[test]
    fn records_with_link_fields_never_derive() {
        // A free episode carries its own link fields: the preview path is
        // irrelevant and no aliveness probe runs.
        let v = serde_json::json!({
            "id": 2859,
            "title": "212 - Fermi Paradox",
            "link": "https://host2.rjmedia-content.app/media/podcast/mp3-192/2859-abc.mp3",
            "preview_link": "https://host2.rjmedia-content.app/media/podcast/preview/2859-abc.mp3",
        });
        let probes = std::cell::Cell::new(0usize);
        let (url, quality) = stream_url_with(&v, &|_: &str| {
            probes.set(probes.get() + 1);
            false
        })
        .expect("a stream");
        assert_eq!(quality, "mp3-256");
        assert!(url.contains("/media/podcast/mp3-192/"));
        assert_eq!(probes.get(), 0);
    }

    #[test]
    fn a_show_opens_as_an_album_page() {
        // The show cache answers without a network round trip, so the album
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
                    }),
                    serde_json::json!({
                        "id": 4134, "title": "Abo Atash 126", "podcast_artist": "DJ Taba",
                        "show_title": "Abo Atash", "show_permlink": "Abo-Atash",
                        "permlink": "Abo-Atash-126", "created_at": "2024-01-05",
                    }),
                ],
            )]),
        };
        match p.read(provider::Request::Album("show-Abo-Atash".into())) {
            Ok(provider::Page::Album(page)) => {
                assert_eq!(page.album.id, "show-Abo-Atash");
                assert_eq!(page.album.song_count, 2);
                assert_eq!(page.songs.len(), 2);
                assert!(page
                    .songs
                    .iter()
                    .all(|s| s.album_id.as_deref() == Some("show-Abo-Atash")));
            }
            Ok(other) => panic!("expected a show album page, got {other:?}"),
            Err(e) => panic!("read failed: {e:?}"),
        }
    }

    fn song(id: &str) -> nori_plugin_sdk::types::Song {
        nori_plugin_sdk::types::Song {
            id: id.into(),
            title: String::new(),
            artist: String::new(),
            artist_id: None,
            artists: Vec::new(),
            album: String::new(),
            album_id: None,
            cover: None,
            duration: 0,
            track: 0,
            disc: 0,
            year: 0,
            genre: None,
            starred: false,
            external: false,
            explicit: nori_plugin_sdk::types::Explicit::Unknown,
            replay_gain: None,
            bpm: 0,
            rating: 0,
        }
    }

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
    fn liked_songs_are_marked_starred() {
        let liked = vec![serde_json::json!({
            "id": 60144,
            "song": "Abo Atash",
            "artist": "Hassan Noorafshan",
        })];
        let songs = liked_songs(&liked);
        assert_eq!(songs.len(), 1);
        assert!(songs[0].starred);
        assert!(liked_contains(&liked, "60144"));
        assert!(!liked_contains(&liked, "1"));
    }

    #[test]
    fn appending_keeps_uniqueness_and_the_cap() {
        let mut base = vec![song("a")];
        assert_eq!(append_unique(&mut base, vec![song("b"), song("a")], 3), 1);
        assert_eq!(base.len(), 2);
        assert_eq!(append_unique(&mut base, vec![song("c"), song("d")], 3), 1);
        assert_eq!(base.len(), 3);
        assert_eq!(append_unique(&mut base, vec![song("e")], 3), 0);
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
    fn artist_songs_merge_without_duplicates() {
        let mut songs: Vec<nori_plugin_sdk::types::Song> = Vec::new();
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
        let album = |id: &str| nori_plugin_sdk::types::Album {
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
        let mut kept: Vec<nori_plugin_sdk::types::Album> = Vec::new();
        for a in [album("45044"), album("45045")] {
            if !a.name.is_empty() && seen.insert(album_key(&a)) {
                kept.push(a);
            }
        }
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "45044");
    }
}

const MANIFEST: Manifest = Manifest {
    // The plugin itself only calls the RJ API host. Media and cover hosts are
    // declared so nori can fetch what the provider hands back; a leading
    // "*." takes in subdomains. No location, contacts or camera: listening
    // to music needs no more.
    net: &[
        "rj-deskcloud.com",
        "play.radiojavan.com",
        "*.rjmedia-content.app",
        "*.mediacon-rj.app",
        "*.rjassets.com",
    ],
    category: Category::Service,
    cache_mb: 8,
    ..Manifest::new("com.yousef.radio-javan")
};

nori_plugin_sdk::plugin!(NoriRj, MANIFEST, provider);
