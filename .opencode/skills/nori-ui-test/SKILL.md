---
name: Nori UI Test
description: Test the Radio Javan plugin in the Windows Nori desktop UI with screenshots and coordinate clicks
---

## Workflow

1. Start with `HANDOFF.md` and `TESTING-STATUS.md`; the current release is rc.32.
2. Ensure Nori is running and the Radio Javan plugin is loaded. For a local Wasm swap, copy
   `plugin.wasm`/`README.md`/`strings` into `%LOCALAPPDATA%\nori\plugins\com.yousef.radio-javan`
   **without deleting** `manifest.bin` or `package.json`, remove stale `compiled-*.cwasm` files, and
   restart Nori. Those two files are host-written install metadata; without them the provider
   picker lists Radio Javan but ignores every click.
3. Keep the Nori window on the primary display. `SetWindowPos` it to `60,80` after each start:
   an `mstsc` topmost `IHWindowClass` "Input Capture Window" covers the left monitor
   (`-2560..0`) and silently eats synthetic clicks there, and PrintWindow captures of a window on
   that monitor go stale.
4. Screenshots and clicks both come from `C:\Users\Yousef\AppData\Local\Temp\opencode`, and both
   need `SetProcessDPIAware()`. The window is physically 150% of the reported bitmap, so:
   - `shot-nori-screen.ps1 -Path <png>`: real `CopyFromScreen` of the window, saved at 1/1.5 so
     bitmap pixels match window-relative coordinates.
   - `click-nori-dpi.ps1 -X <x> -Y <y>`: multiplies bitmap coords by the measured scale, then
     `SetPhysicalCursorPos` + `mouse_event`. `-Right` opens context menus, `-NoClick` only hovers.
   - `crop-png.ps1 -Path <png> -Out <png> -X -Y -W -H -Zoom 2` to read small icons.
   - `probe-nori-windows.ps1 -ScreenX <x> -ScreenY <y>` reports `WindowFromPoint`, which is how to
     prove a click was swallowed by another window.
   Plain `ui.ps1` (UIA bounds + `PrintWindow`) picks the wrong window when RDP is open and reports
   stale frames; `nori-uia-library.ps1` finds no child controls at all.
5. Test Library → Albums/Artists/Songs, Favorites, song likes, a podcast show, and playback.
   Reading the state straight from Radio Javan is more reliable than the UI:
   `library_state.py`, `album_state.py`, `alaki_where.py` and `follows_state.py` report My Music
   counts, album wrappers, and the like/follow lists.
6. Read `C:\Users\Yousef\AppData\Local\nori\logs\nori.log` for API errors; URLs are `[URL removed]`.
   Log growth is also a good "did the click land" test when a screenshot looks unchanged.
7. For Android, use `adb` against `emulator-5554`, dump/pull the UI XML, and inspect it with
   `C:\Users\Yousef\AppData\Local\Temp\opencode\dump_nodes.py`. Type search text with
   `input text 'Word+Word'`; a plain swipe over a search field can land as text input.
8. Report pass/fail results in `TESTING-STATUS.md` and any remaining issues in `HANDOFF.md`.
