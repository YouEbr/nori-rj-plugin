# nori-rj-plugin

Radio Javan as a [nori](https://github.com/norifm/nori) music source: a WebAssembly plugin
that adds browsing, search, playback, likes, follows, playlists, podcasts and downloads on a
**free** Radio Javan account — no paywall, no ad interruptions. It runs inside stock nori
(v1.3.6 or newer); no nori source changes are required.

## What it does

- **Profile setup**: enter your RJ email and password to sign in with an account; or leave
  both fields empty (or type `guest`) to continue as a **guest** with no account — browsing,
  search and playback still work, and likes are kept on the device. A Navidrome/Subsonic
  profile on the same device is untouched.
- **Browse and search**: trending, popular and featured songs, albums, and podcast shows on
  Home; full-text search across songs, albums, artists, playlists and podcasts, including
  podcast shows and their episodes.
- **Playback**: streams resolve to the best available quality — `link` (mp3-256) first, then
  `hq_link` (aac-256), then `lq_link` (aac-128). Premium episodes carry only a preview; the
  plugin derives their full-quality file from the preview path and plays that.
- **Account actions**: like/unlike songs, follow/unfollow artists and shows, follow/unfollow
  playlists, create and edit playlists, and manage Favorites. Radio Javan likes
  (`mp3s_liked` / `podcasts_liked`), followed artists/shows, and My Music saves are separate:
  Library → Songs shows My Music, while Favorites shows liked songs and followed shelves;
  saved albums appear only in Library → Albums because an album heart is an explicit My Music save;
  RJ albums have no separate Like/Follow state. Radio Javan answers an album save with the album
  *and* every song on it, and leaves those songs behind when the album is removed, so this plugin
  takes back the songs its own save added: a saved album stays one album.
  Where Radio Javan refuses a like, the favorite is kept on this device so Nori can retain the
  device marker; a refused album save is reported instead, so no album is quietly kept off Radio
  Javan.
- **My Music is a separate action**: the song/episode menu's and an album's long-press menu
  **RJ My Music: +/-** command explicitly saves or removes the item through RJ's library API. It does
  not change the heart / Favorite state. Add to playlist is a user playlist, and Download is offline
  storage; neither is Add to My Music. Followed shows appear in Library → Playlists with the other
  playlists and shows; Nori owns those shelf names. Liked episodes remain in Favorites until
  explicitly added to My Music.
- **Offline listening**: download songs, albums, playlists and podcasts to play offline;
  nori stores the files on your device.

### Podcasts are playlists

The plugin interface has no podcast read, so each podcast show is represented as a **playlist**
of its episodes, newest first: playlist ids `podcast-show-<permlink>` resolve through RJ's show
endpoint, and episodes are songs attributed to the **DJ** (`podcast_artist`), grouped under their
show playlist. Playing a show plays its newest episode. A resolved show page supplies the full
resolved episode list and its count/duration before Nori's progressive initial page. Landing-page
cards use RJ's rolling browse window, so they leave the full count unknown rather than claiming
a partial window is the whole show. Followed shows are also listed as starred playlist records in
Library → Playlists and Favorites; following a show is separate from liking an episode.

## Permissions

The plugin asks for only what listening to music needs: network access to the Radio Javan
API and its media and cover hosts, and a small cache. No location, contacts or camera, and
no analytics by default. Credentials stay on the device; the password is never logged.

## Build

Requires Rust with the `wasm32-wasip2` target:

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
```

The output is `target/wasm32-wasip2/release/nori_rj_plugin.wasm`. `Cargo.lock` is kept so
builds use the same SDK revision: the nori plugin SDK comes from the upstream repository at
tag `v1.3.6` (`nori-plugin-sdk` in `Cargo.toml`).

### Install

**From a repository (recommended).** In **Settings › Plugins › Get plugins › Repos**, add
`YouEbr/nori-rj-plugin`. nori reads this repository's `index.json`, lists its releases and
installs or updates them (the repository is checked at most once a day; versions can be
pinned). The first signed installation pins the author's Ed25519 key; every later release is
signed with the same key.

**By file (fallback).** Download a `.noriplugin` from
[Releases](https://github.com/YouEbr/nori-rj-plugin/releases), then:
desktop — **Settings › Plugins › Get plugins › Install from file** and pick the file;
Android — move the file to the device, then **Settings › Plugins › Get plugins ›
Install from file**. A local file installs as **Unsigned**.



## Tests

```sh
cargo test -j4          # pure-logic modules (naming, wire parsing) against checked-in fixtures
cargo check --target wasm32-wasip2   # the plugin build itself
```

Fixtures under `tests/fixtures/` were recorded from the live RJ API (public endpoints, plus
one login session; the password is not committed).

## Attribution

Behavior ported from [`xHossein/radiojavanapi`](https://github.com/xHossein/radiojavanapi)
(MIT). A separate, independent downloader lives at
[`YouEbr/rj-download`](https://github.com/YouEbr/rj-download) — its own public repository,
not vendored here and not required by the plugin. The protocol knowledge lives in this
plugin so it keeps working even if those repositories disappear.

## License

MIT — see [LICENSE](LICENSE).