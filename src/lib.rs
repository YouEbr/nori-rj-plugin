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
pub(crate) mod util;
pub(crate) mod wire;

use std::collections::HashMap;

use api::RjClient;
use nori_plugin_sdk::types::{Error, ErrorKind};
use nori_plugin_sdk::{Category, Manifest};
use serde_json::Value;

use crate::podcasts::episode_permlinks;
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
    /// Empty-credential add attempts, for the guest two-step confirmation.
    pub(crate) empty_adds: u32,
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

    /// An anonymous client; any session cookie rides along when there is one.
    pub(crate) fn anon(&self) -> RjClient {
        self.client.clone().unwrap_or_default()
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
            .filter(|e| {
                e.get("type")
                    .and_then(|t| t.as_str())
                    .is_some_and(|t| t == "podcast")
            })
            .collect();
        let mut show_entry: Option<Value> = None;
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
                        let is_episode = entry
                            .get("type")
                            .and_then(|t| t.as_str())
                            .is_some_and(|t| t == "podcast");
                        if !is_episode {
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
    ..Manifest::new("com.yousef.radio-javan")
};

nori_plugin_sdk::plugin!(NoriRj, MANIFEST, provider);
