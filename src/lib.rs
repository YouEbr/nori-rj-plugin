//! Radio Javan as a nori music source: catalog browsing, playback, likes,
//! follows, playlists, podcasts and downloads on a free RJ account.
//!
//! Podcasts are represented as playlists: the provider interface has no
//! podcast read, and RJ exposes no bulk episode list (its show pages keep a
//! rolling window), so each show becomes a playlist of its newest episode.
//! Playlist ids `podcast-<episode-id>` resolve through the podcast endpoint.
//!
//! The provider extension point lives in [`provider`]; the RJ wire types and
//! HTTP client in [`api`] and [`wire`]; id and name handling in [`naming`].
//! This file holds the plugin's state ([`NoriRj`]) and its manifest.

pub(crate) mod account;
pub(crate) mod api;
pub(crate) mod catalog;
pub(crate) mod naming;
pub(crate) mod podcasts;
pub(crate) mod provider;
pub(crate) mod slots;
pub(crate) mod util;
pub(crate) mod wire;

use std::collections::HashMap;

use api::RjClient;
use nori_plugin_sdk::log;
use nori_plugin_sdk::types::{Error, ErrorKind};
use nori_plugin_sdk::{Category, Glyph, ItemKind, Manifest, MenuAction};
use serde_json::Value;

use crate::podcasts::{episode_permlinks, is_episode};
use crate::util::{created_at, guest_marker};

/// The plugin's state for one open profile: its credentials, the live session
/// and the caches nori's calls share.
#[derive(Default)]
pub(crate) struct NoriRj {
    /// The open profile's credentials; the password stays in memory.
    pub(crate) email: String,
    pub(crate) password: String,
    /// The live session, authenticated lazily on first use.
    pub(crate) client: Option<RjClient>,
    pub(crate) signed_in: bool,
    /// The session ended; nori reminds the user to sign in again.
    pub(crate) ended: bool,
    /// Resolved stream URLs by item id, so `source` does not refetch.
    pub(crate) streams: HashMap<String, String>,
    /// Resolved show episodes (raw JSON) by show permlink, for this
    /// instance's lifetime: opening a show twice must not work twice.
    pub(crate) shows: HashMap<String, Vec<Value>>,
    /// Full My Music response for Library Songs and Albums reads. Favorites no
    /// longer includes saved albums because RJ albums have no Like/Follow state.
    /// Cleared after a write so Nori never keeps a stale library page.
    pub(crate) library: Option<Value>,
    /// Empty-credential add attempts, for the guest two-step confirmation.
    pub(crate) empty_adds: u32,
}

fn entry_key(v: &Value) -> Option<String> {
    match v.get("id")? {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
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
    pub(crate) fn authed(&mut self) -> Result<&mut RjClient, Error> {
        self.ensure()?;
        Ok(self.client.as_mut().expect("session set by ensure"))
    }

    /// The full My Music response, fetched once per open profile and shared
    /// by the library reads. A write clears it in `Provider::write`.
    pub(crate) fn library_response(&mut self) -> Result<&Value, Error> {
        if self.library.is_none() {
            let v = self.authed()?.library_full()?;
            self.library = Some(v);
        }
        Ok(self.library.as_ref().expect("library response set"))
    }

    /// An anonymous client; any session cookie rides along when there is one.
    pub(crate) fn anon(&self) -> RjClient {
        self.client.clone().unwrap_or_default()
    }

    /// The My Music item id RJ accepts for an album reference. A reference
    /// built from a library record names it directly; an older one names the
    /// album by a track, whose detail response says which album item RJ saves.
    /// A reference naming neither (a podcast show) has no album save at all.
    pub(crate) fn album_item(&self, id: &str) -> Result<String, Error> {
        if let Some(item) = id.strip_prefix(crate::naming::LIBRARY_ALBUM_PREFIX) {
            return Ok(item.to_string());
        }
        let bare = crate::naming::rj_id(id);
        if bare.is_empty() || !bare.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error {
                kind: ErrorKind::Refused,
                detail: "Radio Javan has no My Music save for this".into(),
            });
        }
        let mut c = self.anon();
        if let Ok(v) = c.song(bare) {
            if let Some(item) = crate::wire::album_dict_id(&v) {
                return Ok(item);
            }
        }
        Ok(bare.to_string())
    }

    /// Flip an album's Radio Javan My Music save by its library album item id.
    /// RJ answers an album save with the album *and* its songs, and leaves those
    /// songs behind when the album is removed, so the rows this save created are
    /// taken back: My Music read before the save and after it, and only rows that
    /// belong to this album. Without either read nothing is removed. A save RJ
    /// will not take is refused, never swallowed: `Unsupported` would leave a
    /// device favorite that nori lists among Favorites though Radio Javan holds
    /// nothing.
    pub(crate) fn album_save(&mut self, item: &str, on: bool) -> Result<(), Error> {
        let before = on.then(|| {
            self.anon().library_full().ok().map(|v| {
                crate::wire::library_wrapper_ids(&v, "mp3")
                    .into_iter()
                    .collect::<std::collections::HashSet<String>>()
            })
        });
        {
            let c = self.authed()?;
            let v = c.library_set(item, "album", on)?;
            let acked = v
                .get("items")
                .and_then(|i| i.as_array())
                .is_some_and(|items| !items.is_empty());
            if on && !acked {
                return Err(Error {
                    kind: ErrorKind::Refused,
                    detail: "Radio Javan could not save this album".into(),
                });
            }
            if on && acked {
                if let Some(before) = before.flatten() {
                    let own: std::collections::HashSet<String> = c
                        .song_album(item)
                        .ok()
                        .map(|d| crate::wire::album_track_ids(&d).into_iter().collect())
                        .unwrap_or_default();
                    let added: Vec<String> = c
                        .library_full()
                        .ok()
                        .map(|v| crate::wire::library_wrapper_ids(&v, "mp3"))
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|id| !before.contains(id) && own.contains(id))
                        .collect();
                    if !added.is_empty() {
                        if let Err(e) = c.library_remove_all(&added, "mp3") {
                            log::write(
                                log::Level::Info,
                                &format!(
                                    "RJ album {item} added {} songs; nori could not take them back: {}",
                                    added.len(),
                                    e.detail
                                ),
                            );
                        }
                    }
                }
            }
        }
        self.library = None;
        Ok(())
    }

    /// The album menu's My Music line: save the album when Radio Javan does not
    /// hold it, remove it when it does.
    pub(crate) fn album_toggle(&mut self, id: &str) -> Result<(), Error> {
        let item = self.album_item(id)?;
        let saved = self
            .library_response()
            .ok()
            .is_some_and(|v| crate::wire::library_has_item(v, &item, "album"));
        self.album_save(&item, !saved)
    }

    /// Merge episode records into the instance cache, removing show records
    /// and avoiding duplicate episodes from multiple browse/search responses.
    pub(crate) fn cache_episodes(&mut self, permlink: &str, entries: Vec<Value>) {
        let cached = self.shows.entry(permlink.to_string()).or_default();
        cached.retain(is_episode);
        for entry in entries {
            if !is_episode(&entry) {
                continue;
            }
            if let Some(key) = entry_key(&entry) {
                if cached
                    .iter()
                    .any(|e| entry_key(e).as_deref() == Some(key.as_str()))
                {
                    continue;
                }
            }
            cached.push(entry);
        }
    }

    /// Resolve a show's episodes newest-first: the search endpoint's rolling
    /// window answers fast and reliably; the show page sits behind a
    /// Cloudflare challenge plain HTTP clients never pass, so it is only a
    /// fallback. Resolved shows are cached for this instance's lifetime.
    /// Shared by show playlists and by show album pages so both views agree.
    ///
    /// The search endpoint already returns full episode records (id, title,
    /// podcast_artist, duration, photo, link, preview_link, show_permlink,
    /// created_at), so we use those entries directly instead of making one
    /// API call per episode permlink. The show page scrape is only a
    /// fallback when search returns no episodes for the show.
    #[cfg_attr(test, allow(unreachable_code, unused_variables, unused_mut))]
    pub(crate) fn resolve_show(&mut self, permlink: &str) -> (Vec<Value>, Option<Value>) {
        let mut c = self.anon();
        // Filter cached entries to episodes only — the home feed caches
        // show entries (type "show") alongside episodes, and show entries
        // carry the show name as title.
        let mut resolved: Vec<Value> = self
            .shows
            .get(permlink)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(is_episode)
            .collect();
        let mut show_entry: Option<Value> = None;
        #[cfg(test)]
        return (resolved, show_entry);
        if let Ok(v) = c.podcast_show(permlink) {
            show_entry = Some(v.clone());
            if let Some(entries) = v.get("podcasts").and_then(|a| a.as_array()) {
                self.cache_episodes(permlink, entries.to_vec());
            }
            resolved = self
                .shows
                .get(permlink)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(is_episode)
                .collect();
            return (resolved, show_entry);
        }
        if resolved.is_empty() {
            let query = permlink.replace('-', " ");
            if let Ok(v) = c.search(&query) {
                show_entry = v
                    .get("shows")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.first().cloned());
                // A standalone mix carries an empty show_permlink and IS its
                // own show: accept its own permlink too. Only episode
                // entries (type "podcast") are included — show entries
                // (type "show") carry the show name as title and would
                // produce a song titled after the show.
                if let Some(arr) = v.get("podcasts").and_then(|a| a.as_array()) {
                    for entry in arr {
                        if !is_episode(entry) {
                            continue;
                        }
                        let same_show = entry
                            .get("show_permlink")
                            .and_then(|s| s.as_str())
                            .is_some_and(|s| s == permlink)
                            || entry
                                .get("permlink")
                                .and_then(|s| s.as_str())
                                .is_some_and(|s| s == permlink);
                        if same_show {
                            resolved.push(entry.clone());
                        }
                    }
                }
                if resolved.is_empty() {
                    // The show page sits behind a Cloudflare challenge plain
                    // HTTP clients never pass: fallback only.
                    let html = c
                        .get_url(&format!(
                            "https://play.radiojavan.com/podcast/show/{permlink}"
                        ))
                        .unwrap_or_default();
                    let permlinks = episode_permlinks(&html, permlink);
                    for per in &permlinks {
                        if let Ok(v) = c.podcast(per) {
                            let single = match v {
                                Value::Array(mut a) => a.drain(..).next().unwrap_or(Value::Null),
                                other => other,
                            };
                            resolved.push(single);
                        }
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
    // One My Music line, on the song/episode menu and on an album's long-press
    // menu. Its label and glyph are fixed at install time (nori resolves them
    // from `strings` with no call into the plugin), so the entry reads as the
    // toggle it is: it saves the item when Radio Javan does not hold it, and
    // removes it when it does.
    menu: &[MenuAction::new(
        "add_to_my_music",
        Glyph::Add,
        &[ItemKind::Song, ItemKind::Album],
    )],
    ..Manifest::new("com.yousef.radio-javan")
};

nori_plugin_sdk::plugin!(NoriRj, MANIFEST, provider, slots);
