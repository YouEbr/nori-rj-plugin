---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.31 test checklist
---

## Start here

1. Read `HANDOFF.md` for the current rc.31 state, RJ API mappings, environment paths, and
   release commit/tag.
2. Read `TESTING-STATUS.md` section 19 for the rc.31 album/Favorites and **RJ My Music: +/-**
   checks; the physical-phone checklist remains open.
3. Check `git status --short` and `git log -3 --oneline`; the current release commit and tag are
   recorded in `HANDOFF.md`.
4. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- Physical Android rc.31 update and the comprehensive phone flow checklist.
- Windows released-package Favorites and menu-label pass; the local-Wasm smoke is complete.
- Saved albums belong only in **Library → Albums**, not **Favorites**. A clean Nori restart clears
  the host-session album-heart overlay; the RJ library read itself excludes them.
- Test the custom **RJ My Music: +/-** slot on phone and Windows. A fresh Android install showed
  the new label, and Alaki's My Music toggle/restore passed without changing the liked count.
- Albums sorting honors `album-sort` where RJ metadata supports it. Artist sorting was verified
  with two saved albums and Title sorting was restored; Library Songs and Artists sorting remain
  Nori host API limitations.
- Hezaro Yek Shab remains a followed show in Library → Playlists; Abo Atash 99 remains a liked
  episode in Favorites unless explicitly added to My Music.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.

## Useful paths

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI: use `PrintWindow` for captures and direct window messages; the dual-display 150%
  setup makes normalized mouse coordinates unreliable while locked.
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `library_state.py` / `podcast_state.py`; emulator is `emulator-5554` (API 37).
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.31`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
