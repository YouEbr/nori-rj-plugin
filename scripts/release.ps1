#requires -Version 5.1
<#
.SYNOPSIS
    Build, package, sign and prepare a nori-rj-plugin release.

.DESCRIPTION
    Runs the CI gates, builds the wasm, stages the package from the REPO ROOT
    files (README.md, strings/en.toml — NOT the stale package/ folder), creates
    a ZIP with forward-slash entry names, validates the structure, computes
    SHA-256, signs and verifies the digest, and updates index.json.

    Does NOT commit, tag or push — those are manual steps you control.

.PARAMETER Version
    The version to release, e.g. 0.1.0-rc.16.

.PARAMETER SignerExe
    Path to the signing tool's signer.exe. Defaults to
    D:\Code.u0\nori-signing\tool\target\release\signer.exe.

.EXAMPLE
    pwsh scripts/release.ps1 -Version 0.1.0-rc.16
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$SignerExe = "D:\Code.u0\nori-signing\tool\target\release\signer.exe"
)

$ErrorActionPreference = 'Stop'

# --- Paths -----------------------------------------------------------------
$RepoRoot   = Split-Path -Parent $PSScriptRoot
$WasmSrc    = Join-Path $RepoRoot "target\wasm32-wasip2\release\nori_rj_plugin.wasm"
$ReadmeSrc  = Join-Path $RepoRoot "README.md"
$StringsSrc = Join-Path $RepoRoot "strings\en.toml"
$IndexJson  = Join-Path $RepoRoot "index.json"
$PkgDir     = Join-Path $RepoRoot "packages"
$PkgPath    = Join-Path $PkgDir "nori-rj-plugin-$Version.noriplugin"
$StageDir   = Join-Path $env:TEMP "nori-rj-stage-$Version"

# --- Helpers ---------------------------------------------------------------
function Write-Step([string]$msg) { Write-Host "==> $msg" -ForegroundColor Cyan }
function Fail([string]$msg)       { Write-Host "ERROR: $msg" -ForegroundColor Red; exit 1 }

# --- 1. CI gates -----------------------------------------------------------
Write-Step "Running CI gates..."
Push-Location $RepoRoot
try {
    cargo fmt --check    | Out-Null; if ($LASTEXITCODE -ne 0) { Fail "cargo fmt --check failed" }
    cargo clippy --all-targets -- -D warnings | Out-Null; if ($LASTEXITCODE -ne 0) { Fail "clippy failed" }
    cargo test           | Out-Null; if ($LASTEXITCODE -ne 0) { Fail "tests failed" }
    cargo check --target wasm32-wasip2 | Out-Null; if ($LASTEXITCODE -ne 0) { Fail "wasm check failed" }
}
finally { Pop-Location }
Write-Host "    All CI gates passed." -ForegroundColor Green

# --- 2. Build wasm ---------------------------------------------------------
Write-Step "Building wasm..."
Push-Location $RepoRoot
try {
    cargo build --release --target wasm32-wasip2 | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "wasm build failed" }
}
finally { Pop-Location }
if (-not (Test-Path $WasmSrc)) { Fail "wasm not found at $WasmSrc" }

# --- 3. Stage package files from REPO ROOT (never package/) ----------------
Write-Step "Staging package files from repo root..."
if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $StageDir "strings") -Force | Out-Null
Copy-Item $WasmSrc    (Join-Path $StageDir "plugin.wasm")     -Force
Copy-Item $ReadmeSrc  (Join-Path $StageDir "README.md")       -Force
Copy-Item $StringsSrc (Join-Path $StageDir "strings\en.toml") -Force

# --- 4. Create ZIP with forward-slash entry names --------------------------
Write-Step "Creating .noriplugin ZIP..."
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
if (Test-Path $PkgPath) { Remove-Item $PkgPath -Force }
$fs  = [System.IO.File]::Open($PkgPath, [System.IO.FileMode]::Create)
$zip = [System.IO.Compression.ZipArchive]::new($fs, [System.IO.Compression.ZipArchiveMode]::Create)
$entries = @(
    @("plugin.wasm",     (Join-Path $StageDir "plugin.wasm")),
    @("README.md",       (Join-Path $StageDir "README.md")),
    @("strings/en.toml", (Join-Path $StageDir "strings\en.toml"))
)
foreach ($e in $entries) {
    $entry  = $zip.CreateEntry($e[0], [System.IO.Compression.CompressionLevel]::Optimal)
    $stream = $entry.Open()
    $bytes  = [System.IO.File]::ReadAllBytes($e[1])
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Dispose()
}
$zip.Dispose()
$fs.Dispose()

# --- 5. Validate the ZIP structure -----------------------------------------
Write-Step "Validating package structure..."
$zipCheck = [System.IO.Compression.ZipFile]::OpenRead($PkgPath)
$names = $zipCheck.Entries | ForEach-Object { $_.FullName }
$zipCheck.Dispose()

$required = @("plugin.wasm", "README.md", "strings/en.toml")
foreach ($r in $required) {
    if ($names -notcontains $r) { Fail "Missing required entry: $r (found: $($names -join ', '))" }
}
foreach ($n in $names) {
    if ($n.Contains('\')) { Fail "Entry uses backslash instead of forward slash: $n" }
}
Write-Host "    Package structure valid: $($names -join ', ')" -ForegroundColor Green

# --- 6. SHA-256 + sign + verify --------------------------------------------
Write-Step "Signing package..."
$Sha256 = (Get-FileHash $PkgPath -Algorithm SHA256).Hash.ToLower()
$signOut = & $SignerExe $PkgPath
if ($LASTEXITCODE -ne 0) { Fail "signer.exe failed" }
$signOut | ForEach-Object { Write-Host "    $_" }
$Signature = ($signOut | Where-Object { $_ -match '^signature=' } | ForEach-Object { $_ -replace '^signature=', '' })
$Key       = ($signOut | Where-Object { $_ -match '^key=' }       | ForEach-Object { $_ -replace '^key=', '' })
if (-not $Signature) { Fail "Could not parse signature from signer output" }

$VerifyExe = Join-Path (Split-Path $SignerExe) "verify.exe"
& $VerifyExe $PkgPath $Signature | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "signature verification failed" }
Write-Host "    Signature verified." -ForegroundColor Green

# --- 7. Update index.json --------------------------------------------------
Write-Step "Updating index.json..."
$json = Get-Content $IndexJson -Raw | ConvertFrom-Json
$newEntry = [ordered]@{
    version   = $Version
    api       = 10
    released  = (Get-Date -Format 'yyyy-MM-dd')
    url       = "packages/nori-rj-plugin-$Version.noriplugin"
    sha256    = $Sha256
    key       = $Key
    signature = $Signature
}
# Prepend to versions (newest first)
$versions = @($newEntry) + @($json.plugins[0].versions)
$json.plugins[0].versions = $versions
$jsonText = $json | ConvertTo-Json -Depth 10
# Write without UTF-8 BOM (PowerShell 5.1 Set-Content -Encoding utf8 adds one)
[System.IO.File]::WriteAllText($IndexJson, $jsonText, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "    index.json updated with $Version" -ForegroundColor Green

# --- Done ------------------------------------------------------------------
Write-Host "" -ForegroundColor Yellow
Write-Host "Release prepared for $Version" -ForegroundColor Green
Write-Host "  Package : $PkgPath"
Write-Host "  SHA256  : $Sha256"
Write-Host "  Key     : $Key"
Write-Host "  Signature: $Signature"
Write-Host "" -ForegroundColor Yellow
Write-Host "Next manual steps:" -ForegroundColor Yellow
Write-Host "  1. Review the diff: git diff index.json"
Write-Host "  2. Commit: git add index.json packages/nori-rj-plugin-$Version.noriplugin Cargo.toml Cargo.lock"
Write-Host "  3. Tag:    git tag v$Version"
Write-Host "  4. Push:   git push origin main && git push origin v$Version"
Write-Host "  5. Release: gh release create v$Version packages/nori-rj-plugin-$Version.noriplugin --title $Version --notes '...'"

# Cleanup staging
if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
