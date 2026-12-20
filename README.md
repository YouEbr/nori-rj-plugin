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
  `hq_link` (aac-256), then `lq_link` (aac-128).
- **Account actions**: like/unlike songs, follow/unfollow artists and playlists, create and
  edit playlists, liked songs as the library, followed artists. Where Radio Javan's like
  endpoint refuses a change, favorites are kept on this device so the Favorites tab works.
- **Downloads**: profile rules allow downloads; saved names are readable
  (`160886-Sasy-Zakaria`), derived from the artist and title.

### Podcasts are playlists

The plugin interface has no podcast read, and Radio Javan exposes no bulk episode list (its
show pages keep a rolling window). So each podcast show is represented as a **playlist** of
its episodes, newest first: playlist ids resolve through the `podcast` endpoint, and episodes
are attributed to the **DJ** (`podcast_artist`), not the show. Playing a show plays its newest
episode.

## Permissions (minimal by design)

The manifest declares only what listening to music needs:

| Declaration | Why |
|---|---|
| `net: rj-deskcloud.com` | The RJ API the plugin calls. |
| `net: play.radiojavan.com` | Show pages and share links. |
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

**Signing-key custody.** The author's private key lives outside this repository, at
`D:\Code.u0\nori-rj-signing\key.hex` (a hex seed, never committed); the public half appears
in `index.json`. Keep the key file safe and back it up yourself: every update of an installed
plugin must be signed with the key its users first pinned.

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