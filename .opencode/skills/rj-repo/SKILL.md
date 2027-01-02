---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.36 test checklist
---

## Start here

0. If the conversation history is gone, ask the user for the resume prompt (kept in their own notes,
   deliberately not in this repository) and read `HANDOFF.md` section 33 meanwhile.

1. Read `HANDOFF.md` **section 33** first — it is the resume point: what is installed where, the
   decisions already taken, and tomorrow's order of work. Then read the rest of `HANDOFF.md` as needed
   for RJ API mappings, environment paths and release commits.
2. Read `TESTING-STATUS.md` section 30 for the rc.36 Windows checklist and section 32 for the guest
   profile pass; sections 21-22 record the
   phone findings, Radio Javan's album fan-out, and nori's menu-API limits.
3. Read `QA-PHONE-WINDOWS.md` — the tests the user runs on the phone and on Windows. Any `... fail:`
   line there is the next thing to fix; when sections A–D are green, publish **v1.0.0**.
4. Check `git status --short` and `git log -3 --oneline`; the current release commit and tag are
   recorded in `HANDOFF.md`.
5. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- **Brainstorm and decide the "disklike" feature** — the user's word, still undefined. Ask which of
  these they mean (or neither): a *dislike* that hides items from Home/search; *disk-like* playback,
  i.e. download-first with network fallback; or a storage view of what nori holds offline. Record the
  choice in `HANDOFF.md` with the Radio Javan endpoints and host capabilities it needs.
- No pull request or feature request is filed against nori (user's decision, 2027-01-01):
  `Temp\opencode\nori-menu-api-request.md` is only a record of what the host cannot do — plan around
  those limits instead of asking upstream to change them.
- Physical Android rc.36 update and the comprehensive phone flow checklist. The emulator covers the
  album save, Favorites layout, song like, artist follow and custom slots; the phone does not yet.
- Windows released-package pass is done: Library → Albums membership, Library → Songs showing saved
  podcasts, and Favorites without albums (after clearing one stale `favorites_here` row that rc.31's
  `Unsupported` album answer persisted). See `HANDOFF.md` §21.
- Android Favorites remains a long list. Windows groups the same starred records into sections;
  plugin-side section labels are not available through the current host API.
- Custom **RJ My Music: +/-** writes passed for song and podcast, and saved podcasts do appear in
  Library → Songs after a full app restart on both clients.
- Album hearts resolve RJ's library album item even from old track-id records; a refused album
  save answers `Refused`, never `Unsupported` (which leaves a device favorite). Saving an album
  also takes back the songs Radio Javan adds with it, so an album stays one album (rc.34
  removes only rows the save itself created, proven by a before/after My Music diff).
- Albums carry the same **RJ My Music: +/-** line as songs, on the album **long-press** menu
  on Android and the album **right-click** menu on Windows. A menu save/remove never touches
  nori's star store, so it creates no Favorites entry at all.
- Windows is testable: move nori onto one monitor, capture with `-Scale 1.5`, click with
  `click-nori-dpi.ps1`; **right-click and click the row within ~1 s** or the menu dismisses
  and the click lands on the page underneath. `Temp\opencode\swap_plugin.py` installs a
  package file without waiting for the index.
- An album appearing in Favorites until the app restarts is nori's in-session star
  overlay (`marked_favourites`), not a saved favorite, and no plugin-side lever removes it.
  Steady state is correct: after a restart Favorites lists no albums at all.
- Nori cannot make a plugin menu entry state-aware: labels are static strings resolved without
  calling the plugin, the glyph enum has no remove/X, and no host import invalidates a page after a
  plugin menu runs. Feature request drafted; the RJ My Music entry stays a single +/- toggle.
- Guest / anonymous profile pass is **done** (see `HANDOFF.md` §31). A guest is made by leaving
  User and Password empty and tapping Add twice. Anonymous Radio Javan browses, searches, opens
  artist / album / playlist pages, streams and downloads; hearts become device favorites with no call
  to Radio Javan (and nori never syncs them, so signing in later does not push them); the
  **RJ My Music** line is still offered to a guest and the plugin declines it, logging
  `RJ My Music: N item(s) skipped, this profile is not signed in to Radio Javan`. Nori has no way to
  hide a plugin menu line for a profile without an account (`menu_entry_shown` only gates `subsonic`),
  so that ask is in the feature-request draft.
- Open idea, no release: a *failed* album save answers `Unsupported`, which lets Nori persist a
  device-local album favorite. A plain error would show the failure without touching Favorites.
- Library Songs and Artists sorting remain Nori host API limitations. Albums sorting honors
  `album-sort` where RJ metadata supports it.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.

## Useful paths

- **The GitHub repo is public.** `HANDOFF.md` and `TESTING-STATUS.md` are gitignored because they name
  the Radio Javan account and local paths — keep them on disk only, and never put credentials or the
  account address in a tracked file (`QA-PHONE-WINDOWS.md`, `README.md`, `index.json`, the skill).

- Android plugin logs: `adb -s emulator-5554 logcat -c` before the action, then
  `adb -s emulator-5554 logcat -d` and look for `plugin com.yousef.radio-javan`. This is how a
  "menu line does nothing" report gets settled: our own `log::write` lines land there too.

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI: keep the Nori window on the primary display. `mstsc`'s topmost `IHWindowClass`
  "Input Capture Window" covers the left monitor and swallows synthetic clicks there, and
  PrintWindow captures go stale. Use the DPI-aware helpers in
  `C:\Users\Yousef\AppData\Local\Temp\opencode`: `click-nori-dpi.ps1` (bitmap coords × 1.5,
  `-Right` for context menus), `shot-nori-screen.ps1` (real screen capture, saved at 1/1.5),
  `crop-png.ps1` and `probe-nori-windows.ps1`. Never extract a `.noriplugin` over an installed
  folder by hand: that removes the host's `manifest.bin`/`package.json`; rebuild them with
  `repair_plugin_meta.py` if it happens.
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `library_state.py` / `album_state.py` / `alaki_where.py` / `follows_state.py`;
  emulator is `emulator-5554` (API 37).
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.36`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
