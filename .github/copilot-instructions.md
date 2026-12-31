# nori-rj-plugin — Agent Instructions

## Resume point (2026-12-30)

Read `HANDOFF.md` and `TESTING-STATUS.md` before starting work. The current release is
`0.1.0-rc.24` (release commit `95a8f71`, tag `v0.1.0-rc.24`); the next release is rc.25.
The handoff contains the RJ My Music/library mapping, Windows/Android paths, cache caveats,
and the remaining UI tests. `.opencode/skills/rj-repo/SKILL.md` points back to both files.

## GitHub hygiene

- **Every bug, feature, or other work item has a Jira ticket.** Do not start
  work without a ticket reference.
- **Commits reference their Jira ticket.** Use one of:
  - `fix: ... (JIRA-123)` — bug fix
  - `feat: ... (JIRA-123)` — new feature
  - `chore: ... (JIRA-123)` — maintenance
  - `Closes JIRA-123` in the commit body — when the work fully resolves the ticket
- **Close the ticket** when the work is merged and verified. Do not leave
  tickets open after the corresponding commit is pushed.
- **Keep documentation in sync.** After each bug fix or feature, revisit
  `README.md`, the `about` text in `index.json`, and `strings/en.toml` to
  ensure they reflect the latest capabilities. Do not let docs drift.

## Testing workflow

For fixes/features needing platform testing:

1. **Quick Windows check**: I can load the wasm directly into the Windows
   install (bypassing release) — ask the user to test on Windows to verify
   the fix works. This skips packaging/signing validation.
2. **Final verification**: Always create a new release (rc.X) and test on
   **both** Windows and Android before considering the fix complete.
3. **Exception**: Android testing always requires a release — manual swap
   only works on Windows.

## Release process

Releases are prepared with `scripts/release.ps1`:

```powershell
pwsh scripts/release.ps1 -Version 0.1.0-rc.25
```

The script runs CI gates, builds the wasm, stages files **from the repo root**
(`README.md`, `strings/en.toml`), creates the `.noriplugin` ZIP with
forward-slash entry names, validates the structure, signs and verifies the
digest, and updates `index.json`. It does **not** commit, tag or push.

## Package storage

- All `.noriplugin` files are kept in `packages/` (tracked in git) and each
  version has its own GitHub release with the package as an asset.
- `index.json` references packages by relative path (`packages/...`) for
  recent versions; older entries may use full GitHub release URLs.
- **Keep all versions.** Do not delete old packages or releases — nori's
  update mechanism reads `index.json` and downloads from the listed URLs.

## Critical pitfalls (learned the hard way)

1. **ZIP entry names must use forward slashes.** `strings/en.toml`, never
   `strings\en.toml`. .NET's `ZipFile.CreateFromDirectory` on Windows uses
   backslashes — do not use it. Use `System.IO.Compression.ZipArchive` and
   create entries with explicit forward-slash names (the release script does
   this).

2. **Never stage package files from the `package/` folder.** It is a stale
   staging area (gitignored) that can drift out of sync with the repo root.
   Always use `README.md` and `strings/en.toml` from the repo root.

3. **The `.noriplugin` is a ZIP** containing exactly:
   - `plugin.wasm`
   - `README.md`
   - `strings/en.toml`

   All three are required. nori rejects packages with missing or misnamed
   entries ("This file isn't a nori plugin").

4. **Sign the SHA-256 digest, not the file bytes.** The signing tool
   (`signer.exe`) prints `sha256=`, `key=`, `signature=`. Verify with
   `verify.exe <pkg> <sig>` before updating `index.json`.

## Release checklist

- [ ] `pwsh scripts/release.ps1 -Version <version>` completes without errors
- [ ] Script output confirms: "Package structure valid" and "Signature verified"
- [ ] `git diff index.json` shows the new entry prepended to `versions[]`
- [ ] Commit `index.json`, `Cargo.toml`, `Cargo.lock`, and the new `.noriplugin`
- [ ] Tag `v<version>`, push `main` + tag
- [ ] `gh release create v<version> packages/nori-rj-plugin-<version>.noriplugin`
- [ ] Test install on both Windows and Android before announcing

