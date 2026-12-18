# Project: nori-rj-plugin

nori-rj-plugin is a VIP Radio Javan music experience delivered as a **plugin for Nori**
(https://github.com/norifm/nori). It plays Radio Javan and exposes what the Radio Javan API
allows — browse, search, stream, like, follow, playlists, podcasts and downloads — on a free
Radio Javan account, with no paywall and no ad interruptions. It runs inside stock nori
(v1.3.6 or newer); **no nori source changes are required or made**.

## Product intent

- Users log in with their free Radio Javan accounts and get the full experience.
- No paid wall: every plugin feature is available without purchase or tier.
- No ad interruptions: no interstitials, banners or promo screens injected by the plugin.
- Profile setup is per-account: a Radio Javan profile coexists with Navidrome/Subsonic and
  local profiles untouched, exactly as nori's multi-profile model allows.

## Platforms

- The plugin runs wherever nori's plugin runtime runs: Android, desktop and terminal.
- v1 focus: Android and Windows desktop. Keep the plugin platform-neutral (WASM component).

## Hard constraints

- **Plugin-only** (user decision, 2026-12-18): no nori fork, no special edits to nori source.
  Anything not possible within the plugin realm is not done. The former `freemium-rj` fork
  repo (core experiments: bare own-profile download names, `Artist/Album/Title` folders) is
  decommissioned and its core changes dropped with it.
- **Vendored operation**: all Radio Javan protocol knowledge (wire format, client behavior)
  lives in this repo. The plugin keeps working even if upstream repositories
  (`norifm/nori`, `xHossein/radiojavanapi`) are archived or go private.
- **Minimal permissions**: request only what a music listener needs — network to the declared
  hosts, credentials on the device. No location, contacts or camera.
- **Privacy**: no analytics by default; RJ credentials stay on the device, never in logs.
- **Backward compatibility**: stock nori behavior is untouched; the plugin is additive.
- **SDK**: `nori-plugin-sdk` comes from upstream nori at tag `v1.3.6` (see Cargo.toml);
  `Cargo.lock` keeps builds reproducible.

## Reference material (port the behavior, do not vendor the Python)

- `xHossein/radiojavanapi` (MIT, Python): the Radio Javan private API wrapper. Last API
  verification 2026-12-03. Capabilities: song/video/podcast/story/playlist/artist/album/user
  info, account info, login, sign-up, like/unlike, follow/unfollow (artist, user, playlist),
  followers/following, playlist CRUD + membership edits, account edit, profile photo, search,
  trending/popular/featured.
- `xHossein/radiojavanapi-rest` (MIT): same library over HTTP — endpoint reference only.
- `rj_download.py` (user's downloader, kept in its own repo): proven behaviors to honor —
  media link priority (mp3-256 > aac-256 > aac-128), `podcast_artist` is the DJ name (raw JSON
  fallback), artist slug `+` → space, title cleanup rules, podcast show pages keep a rolling
  window, album lookup via search → match → album detail, Cloudflare-sensitive pages.

## Conventions

- OpenSpec workflow in `openspec/`; conventional commits; MIT license.
- Plugin follows nori's plugin rules (`docs/developers/plugins.md` upstream): WASM component
  for `wasm32-wasip2`, manifest declaring network hosts and permissions before code runs,
  `strings/en.toml` labels, `.noriplugin` package layout.
- Testing: Rust-level tests first (naming and wire parsing against checked-in live-API
  fixtures); `cargo test -j4` is the fast loop; `cargo build --release --target wasm32-wasip2`
  produces the component.