---
name: Nori UI Test
description: Test the Radio Javan plugin in the Windows Nori desktop UI
---

## Workflow

1. Ensure Nori is running and the local Radio Javan plugin is loaded.
2. Use Windows UI Automation through PowerShell to interact with the native Nori window.
3. Test Home, Search, a podcast show, playback, likes, and a playlist.
4. Read `C:\Users\Yousef\AppData\Local\nori\logs\nori.log` for API errors.
5. Report pass/fail results and any remaining issues.
