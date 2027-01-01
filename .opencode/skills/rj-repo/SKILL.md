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

- Physical Android rc.32 update and the comprehensive phone flow checklist.
- Windows released-package pass: confirm album search/detail favorites, Library → Albums membership,
  and Favorites behavior after clean reads/restarts. The local-Wasm rc.32 check passed.
- Android Favorites remains a long list. Windows groups the same starred records into sections;
  plugin-side section labels are not available through the current host API.
- Custom **RJ My Music: +/-** writes passed for song and podcast. Podcast Library → Songs
  visibility remains a Nori host page-cache issue after the successful RJ write.
- Album favorites now save/remove RJ My Music using `library-album-<nested album id>`. The album
  heart is not an RJ Like/Follow, because RJ has no separate album-like endpoint.
- Library Songs and Artists sorting remain Nori host API limitations. Albums sorting honors
  `album-sort` where RJ metadata supports it.
- Abo Atash's 37-episode page and playback queue on Windows and physical Android.

## Useful paths

- Windows Nori data/log/plugin: `C:\Users\Yousef\AppData\Local\nori`.
- Windows UI: use `PrintWindow` for captures and direct window messages; the dual-display 150%
  setup makes normalized mouse coordinates unreliable while locked.
- Android helpers: `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py` and
  `library_state.py` / `podcast_state.py`; emulator is `emulator-5554` (API 37).
- Release: `pwsh scripts/release.ps1 -Version 0.1.0-rc.32`; the script does not commit/tag/push.
  Preserve `index.json`'s existing formatting and insert only one nine-line entry.
