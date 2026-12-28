//! Account actions: the liked list as the library's favorites.

use nori_plugin_sdk::types::Song;
use serde_json::Value;

use crate::wire;

/// The liked list answered as song records: everything in it IS liked, so
/// each record is marked starred — the Favorites tab filters on that mark.
pub(crate) fn liked_songs(liked: &[Value]) -> Vec<Song> {
    let mut songs: Vec<Song> = liked.iter().filter_map(wire::song).collect();
    for s in &mut songs {
        s.starred = true;
    }
    songs
}

/// Whether the liked list holds `song_id` (RJ answers ids as numbers or
/// strings); a verification read after a star write.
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
}
