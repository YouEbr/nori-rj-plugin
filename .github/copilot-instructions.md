# nori-rj-plugin — Agent Instructions

## Release process

Releases are prepared with `scripts/release.ps1`:

```powershell
pwsh scripts/release.ps1 -Version 0.1.0-rc.16
```

The script runs CI gates, builds the wasm, stages files **from the repo root**
(`README.md`, `strings/en.toml`), creates the `.noriplugin` ZIP with
forward-slash entry names, validates the structure, signs and verifies the
digest, and updates `index.json`. It does **not** commit, tag or push.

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
