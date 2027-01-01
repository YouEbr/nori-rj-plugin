//! Account actions: the liked list as the library's favorites.

use nori_plugin_sdk::types::Song;
use serde_json::Value;

use crate::podcasts::is_episode;
use crate::wire;

/// The liked list answered as song records: everything in it IS liked, so
/// each record is marked starred — the Favorites tab filters on that mark.
pub(crate) fn liked_songs(liked: &[Value]) -> Vec<Song> {
    let mut songs: Vec<Song> = liked
        .iter()
        .filter_map(|e| {
            if e.get("type").and_then(|t| t.as_str()) == Some("show") {
                return None;
            }
            if is_episode(e) {
                wire::episode(e)
            } else {
                wire::song(e)
            }
        })
        .collect();
    for s in &mut songs {
        s.starred = true;
    }
    songs
}

/// Whether the liked list holds `song_id` (RJ answers ids as numbers or
/// strings); a verification read after a star write.
#[cfg(test)]
pub(crate) fn liked_contains(liked: &[Value], song_id: &str) -> bool {
    liked.iter().any(|e| match e.get("id") {
        Some(v) => {
            v.as_str() == Some(song_id) || v.as_i64().is_some_and(|n| n.to_string() == song_id)
        }
        None => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn liked_podcasts_are_mapped_as_episodes() {
        let liked = vec![serde_json::json!({
            "id": 4449,
            "type": "podcast",
            "title": "Abo Atash 127",
            "podcast_artist": "DJ Taba",
            "show_permlink": "Abo-Atash",
            "permlink": "Abo-Atash-127"
        })];
        let songs = liked_songs(&liked);
        assert_eq!(songs.len(), 1);
        assert!(songs[0].id.starts_with("pod-"));
        assert!(songs[0].starred);
    }
}
