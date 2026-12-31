---
name: RJ Repo
description: Resume Radio Javan plugin work from the saved handoff and rc.24 test checklist
---

## Start here

1. Read `HANDOFF.md` for the current rc.24 state, RJ API mappings, environment paths, and
   release commit/tag.
2. Read `TESTING-STATUS.md` for the step-by-step Windows and Android checklist.
3. Check `git status --short` and `git log -1 --oneline`; the rc.24 release commit is `95a8f71`
   and its tag is `v0.1.0-rc.24`.
4. Keep the driver seat. Ask only when a product decision is needed; otherwise run the next
   checklist item and update `TESTING-STATUS.md`.

## Current priorities

- Windows cache/heart refresh and Library → Songs invalidation.
- Favorites saved-album shelf and followed artist `Ali Zand Vakili` after a clean restart.
- `Ace of Spades` heart/like versus Add to My Music; `Dor Dor` show follow.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.
- Physical Android rc24 update/check; the emulator is `emulator-5554` (API 37).

## Useful paths

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI helper: `.opencode/skills/nori-ui-test/ui.ps1` (screenshot/coordinate clicking).
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `count_library.py`.
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.25`; the script does not commit/tag/push.
