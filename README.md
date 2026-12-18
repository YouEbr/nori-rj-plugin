# nori-rj-plugin

Radio Javan as a [nori](https://github.com/norifm/nori) music source: a WebAssembly plugin
that adds browsing, search, playback, likes, follows, playlists, podcasts and downloads on a
**free** Radio Javan account — no paywall, no ad interruptions.

Part of the FreemiumRJ effort (see the private `freemium-rj` repo for the OpenSpec that
drives this plugin).

## What it does

- **Profile setup**: enter your RJ email and password; the plugin signs in and keeps the
  session. A Navidrome/Subsonic profile on the same device is untouched.
- **Browse and search**: trending, popular and featured songs, albums, and podcast shows on
  Home; full-text search across songs, albums, artists, playlists and podcasts.
- **Playback**: streams resolve to the best available quality — `link` (mp3-256) first, then
  `hq_link` (aac-256), then `lq_link` (aac-128).
- **Account actions**: like/unlike songs, follow/unfollow artists and playlists, create and
  edit playlists, liked songs as the library, followed artists.
- **Downloads**: profile rules allow downloads; naming follows the conventions proven by
  `rj_download.py`.

### Podcasts are playlists

The plugin interface has no podcast read, and Radio Javan exposes no bulk episode list (its
show pages keep a rolling window). So each podcast show is represented as a **playlist** of
its newest episode: playlist ids `podcast-<episode-id>` resolve through the `podcast`
endpoint, and episodes are attributed to the **DJ** (`podcast_artist`), not the show.
Full-episode backfill probing is a candidate follow-up change.

## Permissions (minimal by design)

The manifest declares only what listening to music needs:

| Declaration | Why |
|---|---|
| `net: rj-deskcloud.com` | The RJ API the plugin calls. |
| `net: play.radiojavan.com` | Share links. |
| `net: *.rjmedia-content.app`, `*.mediacon-rj.app` | Media hosts the provider hands back. |
| `net: *.rjassets.com` | Cover art host. |
| `category: Service`, `cache_mb: 8` | A music service with a small cache. |

No location, contacts, camera. No analytics by default. Credentials stay on the device;
the password is never written to logs.

## Build

Requires Rust with the `wasm32-wasip2` target:

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
```

The output is `target/wasm32-wasip2/release/nori_rj_plugin.wasm`. `Cargo.lock` is kept so
builds use the same SDK revision. The crate depends on the nori SDK by path
(`../freemium-rj/crates/plugin-sdk`); keep the two folders side by side or adjust the path.

### Install / sideload

Copy the built module as `plugin.wasm` next to `strings/en.toml` in a folder, then
**Settings › Plugins › Get plugins › Install from file** and point at the folder.
A self-hosted repository (`.noriplugin` + static `index.json`) and an upstream submission
to `norifm/nori-plugins` are planned; none of them is required to use this plugin.

## Tests

```sh
cargo test -j4          # pure-logic modules (naming, wire parsing) against checked-in fixtures
cargo check --target wasm32-wasip2   # the plugin build itself
```

Fixtures under `tests/fixtures/` were recorded from the live RJ API (public endpoints, plus
one login session; the password is not committed).

## Attribution

Behavior ported from [`xHossein/radiojavanapi`](https://github.com/xHossein/radiojavanapi)
(MIT) and the user's `rj_download.py` — the Python is not vendored; the protocol knowledge
lives here so the plugin keeps working even if those repositories disappear.

## License

MIT — see [LICENSE](LICENSE).