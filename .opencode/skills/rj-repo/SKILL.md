---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.27 test checklist
---

## Start here

1. Read `HANDOFF.md` for the current rc.27 state, RJ API mappings, environment paths, and
   release commit/tag.
2. Read `TESTING-STATUS.md` for the comprehensive Windows and physical-phone checklist; the
   Android emulator follow/unfollow pass is already complete.
3. Check `git status --short` and `git log -3 --oneline`; rc.27 release commit is `9af3003` and
   its tag is `v0.1.0-rc.27`.
4. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- Windows lock-screen/DPI navigation and the remaining Library Songs/Albums/Artists checks.
- Physical Android rc.27 update and the comprehensive phone flow checklist.
- Dor Dor show follow/unfollow on Windows; the emulator pass added and removed Dor Dor correctly.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.
- Library Songs and Artists sorting remain Nori host API limitations; Albums sorting honors
  `album-sort` where RJ metadata supports it.

## Useful paths

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI: use `PrintWindow` for captures and direct window messages; the dual-display 150%
  setup makes normalized mouse coordinates unreliable while locked.
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `count_library.py`; emulator is `emulator-5554` (API 37).
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.27`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
