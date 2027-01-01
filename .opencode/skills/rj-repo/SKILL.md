---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.32 test checklist
---

## Start here

1. Read `HANDOFF.md` for the current rc.32 state, RJ API mappings, environment paths, and
   release commit/tag.
2. Read `TESTING-STATUS.md` section 21 for the rc.32 follow-up checklist; section 20 records the
   investigation and local verification that led to rc.32.
3. Check `git status --short` and `git log -3 --oneline`; the current release commit and tag are
   recorded in `HANDOFF.md`.
4. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- Physical Android rc.32 update and the comprehensive phone flow checklist. The emulator covers the
  album save, Favorites layout, song like, artist follow and custom slots; the phone does not yet.
- Windows released-package pass is done: Library → Albums membership, Library → Songs showing saved
  podcasts, and Favorites without albums (after clearing one stale `favorites_here` row that rc.31's
  `Unsupported` album answer persisted). See `HANDOFF.md` §21.
- Android Favorites remains a long list. Windows groups the same starred records into sections;
  plugin-side section labels are not available through the current host API.
- Custom **RJ My Music: +/-** writes passed for song and podcast, and saved podcasts do appear in
  Library → Songs after a full app restart on both clients.
- Album favorites now save/remove RJ My Music using `library-album-<nested album id>`. The album
  heart is not an RJ Like/Follow, because RJ has no separate album-like endpoint.
- Open idea, no release: a *failed* album save answers `Unsupported`, which lets Nori persist a
  device-local album favorite. A plain error would show the failure without touching Favorites.
- Library Songs and Artists sorting remain Nori host API limitations. Albums sorting honors
  `album-sort` where RJ metadata supports it.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.

## Useful paths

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
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.32`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
