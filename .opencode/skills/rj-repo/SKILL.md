---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.28 test checklist
---

## Start here

1. Read `HANDOFF.md` for the current rc.28 state, RJ API mappings, environment paths, and
   release commit/tag.
2. Read `TESTING-STATUS.md` for the comprehensive Windows and physical-phone checklist; the
   emulator song and podcast Add / remove My Music passes are complete.
3. Check `git status --short` and `git log -3 --oneline`; rc.28 release commit is `ca25d44` and
   its tag is `v0.1.0-rc.28`.
4. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- Windows lock-screen/DPI navigation and the remaining Library Songs/Albums/Artists checks.
- Physical Android rc.28 update and the comprehensive phone flow checklist.
- Test the custom **Add / remove My Music** slot on phone and Windows, including visible-page
  cache refresh after leaving/reentering Library.
- Hezaro Yek Shab remains a followed show in Library → Playlists; Abo Atash 99 remains a liked
  episode in Favorites unless explicitly added to My Music.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.
- Library Songs and Artists sorting remain Nori host API limitations; Albums sorting honors
  `album-sort` where RJ metadata supports it.

## Useful paths

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI: use `PrintWindow` for captures and direct window messages; the dual-display 150%
  setup makes normalized mouse coordinates unreliable while locked.
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `library_state.py` / `podcast_state.py`; emulator is `emulator-5554` (API 37).
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.28`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
