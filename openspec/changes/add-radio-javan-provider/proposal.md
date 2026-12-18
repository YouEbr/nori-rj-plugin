# Add Radio Javan provider (plugin form)

## Why

The plugin's purpose is a VIP Radio Javan experience: free RJ accounts get the full app —
browse, search, stream, like, follow, playlists, podcasts and downloads — with no paywall and
no ad interruptions.

Nori's built-in providers are all self-hosted/local (Navidrome/Subsonic, local files,
octo-fiesta), but Nori already hosts company services as **plugins**: YouTube Music
(`fm.nori.youtube-music`) and SoundCloud implement the `provider` extension point
(`docs/developers/plugins.md`). Radio Javan fits that exact lane: no business-model conflict,
and the plugin manifest's declared network hosts match our minimal-permissions philosophy.

Decision (user, 2026-12-18): build RJ as a **plugin**, vendor it in this repo, and propose it
upstream to `norifm/nori-plugins`. Sideloading is a documented first-class path, so upstream
acceptance is not required: users can install from a file/folder or add a repository by URL
with a static `index.json`. The first signed installation pins an Ed25519 key; we keep one
signing key for updates. App identity stays Nori-based for now (naming decided at release time).

## What changes

- A new plugin crate (e.g. `plugins/radio-javan/`) written in Rust against `nori-plugin-sdk`,
  compiled to a WebAssembly component, MIT-licensed for upstream compatibility. All RJ protocol
  knowledge (wire types + HTTP client) lives inside it or in a helper crate in this repo —
  vendored operation without `xHossein/radiojavanapi` at build or run time.
- Plugin `Manifest`: id, network hosts (`play.radiojavan.com` and the RJ media CDN hosts,
  e.g. `host*.mediacon-rj.app`), settings rows, and permissions shown to the user before any
  plugin code runs. No location, contacts or camera.
- The RJ HTTP client porting behavior from `xHossein/radiojavanapi` (MIT) and the user's
  `rj_download.py`: email/password login, session cookies, catalog endpoints, search,
  trending/popular/featured, song/album/artist/playlist/podcast pages, like/unlike,
  follow/unfollow, playlist CRUD, media-link priority (mp3-256 > aac-256 > aac-128), raw-JSON
  podcast fallback (`podcast_artist` is the DJ name), artist slug pretty-printing
  (`+` → space), title cleanup rules.
- `provider` extension point implementation: library reads (home/trending, search, artist,
  album, playlist, podcast show, liked songs), page parsing, favorites (likes) and follows,
  playlist edits, stream resolution, covers, downloads rules, sign-in/sign-out/account state.
- Profile kind: a Radio Javan profile maps to the plugin, following the existing
  `youtubeMusic` pattern (stored kind ↔ plugin profile) where the settings layer requires it.
- Distribution, three tracks that all work without upstream approval:
  1. Vendored copy in this repo, bundled/pre-registered in our Android and Windows builds.
  2. Our own plugin repository: signed `.noriplugin` + static `index.json`; users add it by URL.
  3. Upstream PR to `norifm/nori-plugins` per its submission guide (track acceptance; we keep
     plugin-API compatibility ourselves either way).
- Tests: plugin fixture tests (the `crates/plugins/fixture` pattern), host tests, wire/parsing
  unit tests against recorded JSON fixtures, sign-in flow tests. Rust-level tests come first.
- Docs: plugin and provider doc updates, translated plugin strings, crate map.

## Non-goals (later changes)

- RJ sign-up flow inside the app (login with existing free accounts only for now).
- Videos, Stories, profile-photo upload, account edit/deactivation.
- Podcast full-episode backfill probing (rolling-window limitation documented; probing is a
  candidate follow-up change).
- App rebranding/naming (decided at release time; identity stays Nori-based until then).
- macOS/iOS/Linux polish — v1 ships Android + Windows; the plugin runs on Android, desktop and
  terminal per Nori's platform support table.

## Impact

- Affected specs: new capability `radio-javan-provider`; new capability `vip-experience`.
- Affected code: new plugin crate, possibly `crates/settings` (profile kind mapping), build
  wiring for bundling the plugin, test fixtures. Existing Nori behavior is untouched (additive).