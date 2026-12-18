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
use nori_plugin_sdk::types::{
    AlbumPage, ArtistPage, Error, ErrorKind, Found, PlaylistPage, Shelf,
};
use nori_plugin_sdk::{Category, Manifest, Provider};
use serde_json::Value;

/// Playlist ids of podcast episodes carry this prefix.
const PODCAST_PREFIX: &str = "podcast-";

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
}

impl NoriRj {
    /// Signs in once, then keeps the session for this instance.
    fn ensure(&mut self) -> Result<(), Error> {
        if self.client.is_some() && self.signed_in && !self.ended {
            return Ok(());
        }
        if self.email.is_empty() {
            return Err(Error { kind: ErrorKind::Unauthorized, detail: "no account".into() });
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
}

/// Names under a search key: entries are strings or `{name}` records.
fn names_of(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    e.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| e.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn songs_of(items: Option<&Value>) -> Vec<nori_plugin_sdk::types::Song> {
    items
        .and_then(|a| a.as_array())
        .map(|arr| arr.iter().filter_map(wire::song).collect())
        .unwrap_or_default()
}

/// A podcast show's newest episode as a playlist record (see the module docs).
/// The count stays unknown where RJ does not give one.
fn show_record(v: &Value) -> Option<nori_plugin_sdk::types::Playlist> {
    let song = wire::episode(v)?;
    let name = v
        .get("show_title")
        .and_then(|s| s.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| song.title.clone());
    Some(nori_plugin_sdk::types::Playlist {
        id: format!("{PODCAST_PREFIX}{}", song.id),
        name,
        comment: None,
        owner: if song.artist.is_empty() { None } else { Some(song.artist.clone()) },
        song_count: None,
        duration: 0,
        cover: song.cover.clone(),
        starred: None,
    })
}

impl Provider for NoriRj {
    fn info(&mut self) -> Option<provider::ProviderInfo> {
        Some(provider::ProviderInfo {
            fields: vec![
                provider::FieldSpec { field: provider::Field::User, advanced: false },
                provider::FieldSpec { field: provider::Field::Password, advanced: false },
            ],
            sign_in: Vec::new(),
            identities: None,
        })
    }

    fn ready(&mut self, profile: provider::Profile) -> bool {
        !profile.user.trim().is_empty() && !profile.password.is_empty()
    }

    fn check(&mut self, profile: provider::Profile) -> Result<provider::Profile, Error> {
        log::write(log::Level::Info, &format!("check: user={} password_len={}", profile.user.trim(), profile.password.len()));
        let mut c = RjClient::new();
        c.app_config()?;
        c.login(profile.user.trim(), &profile.password)?;
        Ok(profile)
    }

    fn rules(&mut self, profile: provider::Profile, guest: bool) -> Option<provider::ProfileRules> {
        let has_account = !guest && !profile.user.trim().is_empty();
        Some(provider::ProfileRules {
            account: has_account && !self.ended,
            downloads: true,
            radio: false,
            feed: true,
            stars: has_account,
            scrobbles: false,
            sections: vec![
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
        self.streams.clear();
    }

    fn read(&mut self, request: provider::Request) -> Result<provider::Page, Error> {
        match request {
            provider::Request::HomeFeed => {
                let mut c = self.anon();
                let mut shelves: Vec<Shelf> = Vec::new();
                for (title, kind) in [("Trending", "trending"), ("Popular", "popular"), ("Featured", "featured")] {
                    let items = c.browse("mp3s", kind, 1).unwrap_or_default();
                    let songs: Vec<nori_plugin_sdk::types::Song> =
                        items.iter().filter_map(wire::song).collect();
                    if !songs.is_empty() {
                        shelves.push(Shelf { title: title.to_string(), songs, albums: Vec::new(), artists: Vec::new(), playlists: Vec::new() });
                    }
                }
                // Albums shelf: one record per album id.
                let album_items = c.browse("mp3s", "albums", 1).unwrap_or_default();
                let mut seen: HashSet<String> = HashSet::new();
                let albums: Vec<nori_plugin_sdk::types::Album> = album_items
                    .iter()
                    .filter_map(wire::album)
                    .filter(|a| !a.name.is_empty() && seen.insert(a.id.clone()))
                    .collect();
                if !albums.is_empty() {
                    shelves.push(Shelf { title: "Albums".to_string(), songs: Vec::new(), albums, artists: Vec::new(), playlists: Vec::new() });
                }
                // Podcasts shelf: shows as playlists (see the module docs).
                let shows = c.browse("podcasts", "shows", 1).unwrap_or_default();
                let podcasts: Vec<nori_plugin_sdk::types::Playlist> =
                    shows.iter().filter_map(show_record).collect();
                if !podcasts.is_empty() {
                    shelves.push(Shelf { title: "Podcasts".to_string(), songs: Vec::new(), albums: Vec::new(), artists: Vec::new(), playlists: podcasts });
                }
                Ok(provider::Page::Feed(shelves))
            }
            provider::Request::Search((query, ..)) => {
                let mut c = self.anon();
                let v = c.search(&query)?;
                let songs = songs_of(v.get("mp3s"));
                let mut seen: HashSet<String> = HashSet::new();
                // Search album entries are song-shaped; keep one record per album.
                let albums: Vec<nori_plugin_sdk::types::Album> = v
                    .get("albums")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(wire::album)
                            .filter(|a| !a.name.is_empty() && seen.insert(a.id.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let artists: Vec<nori_plugin_sdk::types::Artist> = names_of(&v, "artists")
                    .into_iter()
                    .map(|name| wire::artist(&name, None, None))
                    .collect();
                let playlists: Vec<nori_plugin_sdk::types::Playlist> = v
                    .get("playlists")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().filter_map(wire::playlist).collect())
                    .unwrap_or_default();
                Ok(provider::Page::Found(Found { songs, albums, artists, playlists }))
            }
            provider::Request::Song(id) => {
                let mut c = self.anon();
                let v = c.song(&id)?;
                if let Some((url, _)) = naming::media_link(&v) {
                    self.streams.insert(id, url);
                }
                match wire::song(&v) {
                    Some(s) => Ok(provider::Page::OneSong(Some(s))),
                    None => Ok(provider::Page::None),
                }
            }
            provider::Request::Album(id) => {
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
                            Ok(provider::Page::Album(AlbumPage { album, songs: vec![] }))
                        }
                        None => Ok(provider::Page::None),
                    },
                }
            }
            provider::Request::Artist(name) => {
                let mut c = self.anon();
                let v = c.artist(&name)?;
                let photo = v.get("photo").and_then(|p| p.as_str()).map(|s| s.to_string());
                // The artist's album list is song-shaped; keep one record per album.
                let mut seen: HashSet<String> = HashSet::new();
                let albums: Vec<nori_plugin_sdk::types::Album> = v
                    .get("albums")
                    .and_then(|a| a.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(wire::album)
                            .filter(|a| !a.name.is_empty() && seen.insert(a.id.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let top_songs: Vec<nori_plugin_sdk::types::Song> = v
                    .get("mp3s")
                    .and_then(|a| a.as_array())
                    .map(|arr| arr.iter().take(30).filter_map(wire::song).collect())
                    .unwrap_or_default();
                let artist = wire::artist(&name, photo.as_deref(), Some(albums.len() as u32));
                Ok(provider::Page::Artist(ArtistPage { artist, albums, top_songs }))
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
                let songs: Vec<nori_plugin_sdk::types::Song> = liked.iter().filter_map(wire::song).collect();
                Ok(provider::Page::Songs(songs))
            }
            provider::Request::Artists => {
                let c = self.authed()?;
                let v = c.own_profile()?;
                let artists: Vec<nori_plugin_sdk::types::Artist> = names_of(&v, "artists")
                    .into_iter()
                    .map(|name| wire::artist(&name, None, None))
                    .collect();
                Ok(provider::Page::Artists(artists))
            }
            provider::Request::Albums((_, count, offset)) => {
                let mut c = self.anon();
                let items = c.browse("mp3s", "albums", (offset / 20) as u32 + 1)?;
                let mut seen: HashSet<String> = HashSet::new();
                let albums: Vec<nori_plugin_sdk::types::Album> = items
                    .iter()
                    .filter_map(wire::album)
                    .filter(|a| !a.name.is_empty() && seen.insert(a.id.clone()))
                    .skip((offset % 20) as usize)
                    .take(count as usize)
                    .collect();
                Ok(provider::Page::Albums(albums))
            }
            provider::Request::Playlist(id) => {
                if let Some(episode) = id.strip_prefix(PODCAST_PREFIX) {
                    let mut c = self.anon();
                    let v = c.podcast(episode)?;
                    // One episode normally; an array would be a fuller answer.
                    let items: Vec<Value> = match v {
                        Value::Array(a) => a,
                        _ => vec![v],
                    };
                    let songs: Vec<nori_plugin_sdk::types::Song> =
                        items.iter().filter_map(wire::episode).collect();
                    return match items.iter().find_map(show_record) {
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
                    // The toggle semantics of radiojavanapi's __like__/__unlike__.
                    let first = c.vote_toggle(&id, "mp3")?;
                    let has_vote = first.get("vote").is_some();
                    if on && !has_vote {
                        c.vote_toggle(&id, "mp3")?;
                    } else if !on && has_vote {
                        c.vote_toggle(&id, "mp3")?;
                    }
                    Ok(())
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
                let new_id = c.create_playlist(&name, first)?;
                for song in rest {
                    c.add_to_playlist(&new_id, song)?;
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
                    if !have.contains(&song) {
                        c.add_to_playlist(&playlist_id, &song)?;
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

    fn source(&mut self, id: String, _: Option<u32>, _: provider::StreamUse) -> Result<provider::StreamSource, Error> {
        if let Some(url) = self.streams.get(&id) {
            return Ok(provider::StreamSource { url: url.clone(), length: None, part: None });
        }
        let podcast = id.starts_with(PODCAST_PREFIX);
        let item = match id.strip_prefix(PODCAST_PREFIX) {
            Some(rest) => rest.to_string(),
            None => id.clone(),
        };
        let mut c = self.anon();
        let v = if podcast { c.podcast(&item)? } else { c.song(&item)? };
        let (url, _) = naming::media_link(&v).ok_or_else(|| Error {
            kind: ErrorKind::NotFound,
            detail: "no media link".into(),
        })?;
        self.streams.insert(id, url.clone());
        Ok(provider::StreamSource { url, length: None, part: None })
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
        c.own_profile().ok()?.get("photo").and_then(|p| p.as_str()).map(|s| s.to_string())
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