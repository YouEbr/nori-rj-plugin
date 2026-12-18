# Tasks: add-radio-javan-provider

> **Phase gate (user decision, 2026-12-18):** Phase 1 focuses only on the plugin. After the
> user tests the plugin themselves, discuss next steps before starting Phase 2.
> **Location (user decision, 2026-12-18, revised):** the plugin lives in its own repo,
> `YouEbr/nori-rj-plugin` (public), cloned at `D:\Code.u0\nori-rj-plugin` — a standalone
> crate depending on `nori-plugin-sdk` from upstream nori at tag `v1.3.6`. Plugin-only
> scope: no nori fork, no nori source edits; the former freemium-rj fork repo is
> decommissioned and its core experiments dropped with it.

## Phase 1 — Plugin scaffold and RJ API client (vendored)

- [x] 1.1 Scaffold the plugin crate (`YouEbr/nori-rj-plugin`, crate `nori-rj-plugin`) against
  `nori-plugin-sdk` (upstream git, tag `v1.3.6`) with a `Manifest` constant
  (id `com.yousef.radio-javan`, net hosts rj-deskcloud.com, play.radiojavan.com,
  *.rjmedia-content.app, *.mediacon-rj.app, *.rjassets.com) and the `plugin!` macro.
  MIT license. Builds: `cargo build --release --target wasm32-wasip2` (419 KB wasm).
- [x] 1.2 Put the RJ wire types and HTTP client in the plugin (or a helper crate in this repo):
  song, album, artist, playlist, podcast/show/episode, user/account, search, trending. Keep
  optional fields optional (pydantic strictness in `radiojavanapi` dropped fields like
  `podcast_artist` — keep the raw fields we need). No nori-core dependency beyond the SDK.
- [x] 1.3 Record JSON fixtures from the live API (checked in under the plugin's `tests/`):
  one song, one album (via search → id), one artist (with `mp3s`), one playlist, one podcast
  episode (raw JSON, including `podcast_artist`), one search response, trending.
- [x] 1.4 Implement the RJ HTTP client: login with email/password, session cookie handling,
  endpoint calls matching the wire types. Honor `rj_download.py` behaviors: title cleanup,
  artist slug `+` → space, media-link priority mp3-256 > aac-256 > aac-128, raw podcast JSON
  fallback. Unit-test every parser against the fixtures from 1.3.
- [ ] 1.5 Document the endpoint surface and any Cloudflare-sensitive pages in
  `docs/developers/` (note which endpoints need browser-like headers).
  (Endpoints are documented in the plugin's `api.rs` and README.)

## Phase 2 — Provider extension point

- [x] 2.1 Implement the `provider` extension point: `info` (form fields: email, password),
  `ready`, `check`, sign-in/sign-out/account, catalog reads and page parsing (home/trending,
  search, artist, album, playlist, podcast show, liked songs), likes/follows, playlist edits,
  stream resolution (direct media URLs), covers, rules enabling downloads, favorites behavior.
- [ ] 2.2 Profile kind mapping: if the settings layer requires a stored kind for plugin
  profiles (as `youtubeMusic` does), add the Radio Javan kind mapping to the plugin id;
  otherwise rely on the generic plugin profile flow. Verify `ServerKind::from_id` behavior.
- [ ] 2.3 Translated plugin strings (e.g. `strings/en.toml`, following the fixture plugin's
  layout) and verify provider labels render correctly in each client's provider list.
  (Strings shipped in the plugin; label rendering check pending the client builds — Phase 4.)

## Phase 3 — Packaging, sideloading and upstream

- [ ] 3.1 Generate and keep one Ed25519 signing key for the plugin; document key custody.
  First installation pins the key; updates must reuse it.
- [ ] 3.2 Publish a plugin repository in this repo (or a sibling static index): signed
  `.noriplugin` + static `index.json` at a known URL; verify "Get plugins" can add it by URL
  (or `user/repo` form).
- [ ] 3.3 Bundle/pre-register the plugin in our Android and Windows builds so users never
  depend on the upstream catalog or on network access to our index at install time.
- [ ] 3.4 Prepare the upstream submission for `norifm/nori-plugins` per its submission guide
  (MIT, workspace layout). Open the PR only when the user authorizes; track acceptance and
  keep plugin-API compatibility ourselves either way.

## Phase 4 — Clients and behavior checks

- [ ] 4.1 Android: install the plugin (file or added repository), add an RJ profile, verify
  sign-in, browse, play, like, follow, playlist edit, download. Check the rendered result and
  the reverse action (close/reopen) per `AGENTS.md`.
- [ ] 4.2 Windows desktop: same checks through the desktop client.
- [ ] 4.3 Verify coexistence: an RJ profile and a Navidrome profile side by side; source
  routing and groups keep working.
- [ ] 4.4 Permissions audit: the manifest shows only the declared network hosts; Android
  requests nothing beyond what Nori already needs; no location, contacts or camera.

## Phase 5 — Tests and docs

- [ ] 5.1 Plugin fixture tests following `crates/plugins/fixture` plus host tests
  (`tests/host.rs` pattern): install checks, manifest permissions, HTTP hosts.
- [ ] 5.2 Sign-in flow tests: success, wrong credentials, expired session reminder path.
- [ ] 5.3 Run the Rust test suites (plugin crate, `nori-core`, host); note the tested revision.
- [ ] 5.4 Update `docs/developers/plugins.md` and `providers.md` references, `crates/README.md`
  crate map, and the VIP/no-ads guarantee note in the README.

## Phase 6 — Close-out

- [ ] 6.1 Update this change's specs if implementation discovered new behavior (spec stays truth).
- [ ] 6.2 Archive the change with `openspec archive` once verified on Android + Windows.

## User-reported fixes (2026-12-18)

- [x] Readable download names: composite song ids (numeric RJ id plus an artist-title
  slug), `rj_id` recovers the numeric id for every RJ endpoint call; verified the
  filenames saved on disk (bare `160886-Sasy-Zakaria` after the own-profile naming
  change below).
- [x] Lists page beyond the first 20 items: home shelves walk up to 3 browse pages
  (cap 60 per shelf); album list reads walk up to 10 pages honoring count/offset.
  Verified: Trending/Popular/Featured 60 songs, Albums 34, Podcasts 23 playlists.
- [x] Search maps podcast shows and episodes to one playlist per unique show (owner the
  DJ); the artist endpoint enriches songs and shows, deduped by id, its errors ignored.
- [x] Show episode resolution: the show page's HTML scrape, with a search-based fallback
  because the show page sits behind a Cloudflare challenge plain HTTP clients cannot pass.
- [x] Album records keyed by a track id (RJ's own namespace), deduped by name and
  artist: album shelves and album pages open and list tracks; verified live.

## User-reported fixes, round 2 (2026-12-18)

- [x] Favorites kept on this device when the account's like write does not land: the
  star write answers `Unsupported`, nori keeps the favorite locally and the Favorites
  tab shows it; the account vote stays best-effort (the vote endpoint answers
  `success:false` for free accounts — probed across endpoints, ids, types and bodies).
- [x] Episode playback: podcast ids live in their own RJ namespace (`pod-` prefix over
  the numeric id); song reads, stream resolution and likes use the podcast endpoint
  for episode ids; verified against the live API (mp3?id and podcast?id answer
  different records for the same number).
- [x] Own-profile download names are bare (no owner suffix): core transfers `Held::name`
  drops the owner mark for the profile's own rows, keeps it for group members and
  sources; `of_name` resolution covered by the transfers tests; verified on disk.
- [x] Show pages list episodes newest first: the show page's scrape unioned with the
  search endpoint's rolling window, deduped, capped at 30, ordered by created_at;
  playing a show plays its newest episode.
- [x] Home Podcasts shelf unions browse kinds shows, popular, featured and talk,
  deduped by show, capped at 60.
- [x] Library All offers an Albums shelf: the profile rules offer albums alongside
  songs, favorites, artists and playlists; unit-tested.

## Download folder structure (user scope, 2026-12-18 — closed: out of scope)

User decision (plugin-only): no nori fork and no nori source edits; anything not possible
within the plugin realm is not done. Plugins have no filesystem access (plugins.md), so a
plugin-side folder organizer is impossible; folder-structured downloads are therefore out of
scope. The client keeps flat composite-id names. The core experiments (bare own-profile
names, `Artist/Album/Title` folders) lived in the decommissioned freemium-rj fork and were
dropped with it.

- [x] Spec: Downloads requirement records the plugin-only constraint and flat naming;
  validated strict.
- [x] Core experiments dropped with the freemium-rj repo; the plugin needs no nori changes.