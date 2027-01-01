//! Nori's custom menu slots. RJ's heart remains a Favorite; this separate
//! action toggles the explicit My Music library save for a song or episode.

use nori_plugin_sdk::log;
use nori_plugin_sdk::slots::Item;
use nori_plugin_sdk::Slots;

use crate::{naming, wire, NoriRj};

impl Slots for NoriRj {
    fn menu(&mut self, action: String, items: Vec<Item>) {
        if action != "add_to_my_music" {
            return;
        }

        // Clone the response so the client borrow can be released before the
        // authenticated writes below. A failed read means we do not know the
        // saved state; adding is idempotent and is the safe fallback.
        let library = self.library_response().ok().cloned();
        let mut writes = Vec::new();
        for item in items {
            let Item::Song(song) = item else {
                continue;
            };
            let id = naming::rj_id(&song.id).to_string();
            if id.is_empty() {
                continue;
            }
            let kind = if naming::is_pod(&song.id) {
                "podcast"
            } else {
                "mp3"
            };
            let saved = library
                .as_ref()
                .is_some_and(|v| wire::library_has_item(v, &id, kind));
            writes.push((id, kind, !saved));
        }
        if writes.is_empty() {
            return;
        }

        // Guests have an anonymous client but no account library to write.
        if self.authed().is_err() || !self.signed_in {
            return;
        }
        let Some(c) = self.client.as_mut() else {
            return;
        };
        for (id, kind, on) in writes {
            if let Err(e) = c.library_set(&id, kind, on) {
                log::write(
                    log::Level::Info,
                    &format!("RJ My Music write {kind} {id} on={on} failed: {}", e.detail),
                );
            }
        }
        // The next Library Songs/Albums read must fetch RJ again. Favorites no
        // longer reads saved albums because RJ albums have no Like/Follow state.
        self.library = None;
    }
}
