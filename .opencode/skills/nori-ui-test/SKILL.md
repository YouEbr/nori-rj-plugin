---
name: Nori UI Test
description: Test the Radio Javan plugin in the Windows Nori desktop UI with screenshots and coordinate clicks
---

## Workflow

1. Start with `HANDOFF.md` and `TESTING-STATUS.md`; the current release is rc.24.
2. Ensure Nori is running and the local Radio Javan plugin is loaded. For a local Wasm swap,
   remove stale `compiled-*.cwasm` files and restart Nori before trusting the UI.
3. Windows UI Automation sees the Nori window but no child controls. Use
   `C:\Users\Yousef\AppData\Local\Temp\opencode` screenshots and coordinate clicking through
   `.opencode\skills\nori-ui-test\ui.ps1` (`shot`, `click -X <x> -Y <y>`, `type`, `scroll`).
4. Test Library → Albums/Artists/Songs, Favorites, song likes, a podcast show, and playback.
5. Read `C:\Users\Yousef\AppData\Local\nori\logs\nori.log` for API errors; URLs are `[URL removed]`.
6. For Android, use `adb` against `emulator-5554`, dump/pull the UI XML, and inspect it with
   `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py`.
7. Report pass/fail results in `TESTING-STATUS.md` and any remaining issues in `HANDOFF.md`.
