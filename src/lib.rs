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

use std::collections::HashMap;

use api::RjClient;
use nori_plugin_sdk::types::Error;
use nori_plugin_sdk::{Category, Manifest, Provider};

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
            return Err(Error { kind: nori_plugin_sdk::types::ErrorKind::Unauthorized, detail: "no account".into() });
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
                if matches!(e.kind, nori_plugin_sdk::types::ErrorKind::Unauthorized) {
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

impl Provider for NoriRj {}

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