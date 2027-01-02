//! Nori's custom menu slots. RJ's heart remains a Favorite; this separate
//! action toggles the explicit My Music library save for a song, an episode or an
//! album. Albums go through the provider's own save path, which resolves RJ's
//! album item and takes back the songs an album save fans out into My Music.

use nori_plugin_sdk::log;
use nori_plugin_sdk::slots::Item;
use nori_plugin_sdk::Slots;

use crate::{naming, wire, NoriRj};

impl Slots for NoriRj {
    fn menu(&mut self, action: String, items: Vec<Item>) {
        if action != "add_to_my_music" {
            return;
        }
        // Only an account has a My Music to write to: a guest profile holds an
        // anonymous session, and a profile nori never gave credentials to cannot
        // sign in here. Both cases used to leave the menu line doing nothing at
        // all, indistinguishable from nori never calling it, so say what stopped.
        let stopped = if self.authed().is_ok() && self.signed_in {
            None
        } else {
            Some(if self.signed_in {
                "no Radio Javan session"
            } else {
                "this profile is not signed in to Radio Javan"
            })
        };
        if let Some(why) = stopped {
            log::write(
                log::Level::Info,
                &format!("RJ My Music: {} item(s) skipped, {why}", items.len()),
            );
            return;
        }
        log::write(
            log::Level::Info,
            &format!("RJ My Music: {} item(s)", items.len()),
        );

        // Clone the response so the client borrow can be released before the
        // authenticated writes below. A failed read means we do not know the
        // saved state; adding is idempotent and is the safe fallback.
        let library = self.library_response().ok().cloned();
        let mut writes = Vec::new();
        let mut albums = Vec::new();
        for item in items {
            match item {
                Item::Song(song) => {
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
                Item::Album(album) => albums.push(album.id),
                _ => {}
            }
        }
        if !writes.is_empty() {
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
        }
        // Albums save through the provider's own path, which resolves RJ's album
        // item and takes back the songs an album save fans out into My Music.
        for id in albums {
            if let Err(e) = self.album_toggle(&id) {
                log::write(
                    log::Level::Info,
                    &format!("RJ My Music album {id} failed: {}", e.detail),
                );
            }
        }
        // The next Library Songs/Albums read must fetch RJ again. Favorites no
        // longer reads saved albums because RJ albums have no Like/Follow state.
        self.library = None;
    }
}
