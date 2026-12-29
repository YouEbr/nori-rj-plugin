//! Small shared helpers: list merging, ordering, stream selection and the
//! guest-credential marker.

use nori_plugin_sdk::types::Song;
use serde_json::Value;

use crate::api;
use crate::naming;

/// Append `add` to `base` keeping uniqueness by song id and the cap, newest
/// first; returns how many were added.
#[allow(dead_code)]
pub(crate) fn append_unique(base: &mut Vec<Song>, add: Vec<Song>, cap: usize) -> usize {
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

/// The created_at stamp of an episode record, for newest-first ordering.
pub(crate) fn created_at(v: &Value) -> &str {
    v.get("created_at").and_then(|s| s.as_str()).unwrap_or("")
}

/// The record's best stream url: `naming::media_link`, and for premium-wall
/// episodes — whose API payload carries only a `preview_link` — the
/// full-quality file derived from the preview path and confirmed alive (the
/// bypass proven by `rj_download.py`). The preview itself stays the fallback
/// when no derived file is alive.
pub(crate) fn stream_url(v: &Value) -> Option<(String, &'static str)> {
    stream_url_with(v, &api::url_alive)
}

/// `stream_url` with the aliveness check injected, so the selection logic is
/// testable without a network round trip.
pub(crate) fn stream_url_with(
    v: &Value,
    alive: &dyn Fn(&str) -> bool,
) -> Option<(String, &'static str)> {
    let (url, quality) = naming::media_link(v)?;
    if quality != "preview" {
        return Some((url, quality));
    }
    let candidates = naming::premium_candidates(&url);
    for (candidate, candidate_quality) in &candidates {
        if alive(candidate) {
            return Some((candidate.clone(), candidate_quality));
        }
    }
    // The aliveness probe is unreliable on some platforms: Android's
    // transport fails it for derived tiers that curl confirms alive, and
    // Windows can hit a stale transport connection. Derived tiers are
    // reliably alive per `rj_download.py`, and the preview is only a
    // teaser — so when no probe confirms, still prefer the best derived
    // tier. If it is genuinely dead, playback fails loudly instead of
    // silently playing the wrong content.
    if let Some((candidate, candidate_quality)) = candidates.first() {
        return Some((candidate.clone(), candidate_quality));
    }
    Some((url, quality))
}

/// Whether a credential value means "no account": empty, or the typed
/// marker `guest`.
pub(crate) fn guest_marker(s: &str) -> bool {
    s.trim().is_empty() || s.trim().eq_ignore_ascii_case("guest")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Song {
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
    fn appending_keeps_uniqueness_and_the_cap() {
        let mut base = vec![song("a")];
        assert_eq!(append_unique(&mut base, vec![song("b"), song("a")], 3), 1);
        assert_eq!(base.len(), 2);
        assert_eq!(append_unique(&mut base, vec![song("c"), song("d")], 3), 1);
        assert_eq!(base.len(), 3);
        assert_eq!(append_unique(&mut base, vec![song("e")], 3), 0);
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
        // No tier is alive per the probe: still prefer the best derived
        // tier (mp3-256) over the preview, since the probe is unreliable
        // on some platforms and derived tiers are reliably alive.
        let (url, quality) = stream_url_with(&v, &|_: &str| false).expect("a stream");
        assert_eq!(quality, "mp3-256");
        assert!(url.contains("/mp3-256/"));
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
}
