#Requires -Version 5.1
<#
.SYNOPSIS
    wikicraft release: gates, release build, smoke, exes + OCR models + launcher zip + NSIS installer + mcpb bundle, checksums.

.DESCRIPTION
    Pure-Rust egui + MCP release pipeline. Ships as plain executables,
    portable launcher zip, and Anthropic-standard .mcpb bundle.
    By default this only BUILDS and STAGES artifacts in dist/. Nothing is tagged, pushed or
    uploaded unless -Publish is given. Exits at the first failed phase.

.PARAMETER SkipGates
    Skip fmt, clippy and tests.

.PARAMETER SkipMcpb
    Skip the mcpb bundle.

.PARAMETER SkipInstaller
    Skip the NSIS per-user installer (dist/<repo>-<version>-setup.exe).
    Without this switch, makensis must be on PATH or in Program Files (x86)\NSIS.

.PARAMETER Dist
    Folder for the artifacts (default dist\ in the repo). It is emptied first.

.PARAMETER Publish
    After a successful build: create the git tag, push it, create the GitHub release with
    CHANGELOG_LATEST.md as notes and upload the artifacts. Requires gh and a clean main branch.

.EXAMPLE
    pwsh -NoProfile -File scripts/release.ps1
    pwsh -NoProfile -File scripts/release.ps1 -Publish
#>
param(
    [switch]$SkipGates,
    [switch]$SkipMcpb,
    [switch]$SkipInstaller,
    [switch]$Publish,
    [string]$Dist
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $PSScriptRoot
$RepoName = Split-Path -Leaf $RepoRoot
# -Dist: stage into another folder (so a parallel session's dist\ is left alone).
if (-not $Dist) { $Dist = Join-Path $RepoRoot 'dist' }
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

function Write-Phase { param([string]$m) Write-Host ''; Write-Host "=== $m ===" -ForegroundColor Cyan }
function Write-Ok { param([string]$m) Write-Host "  [ok] $m" -ForegroundColor Green }
function Write-Info { param([string]$m) Write-Host "  [..] $m" -ForegroundColor Gray }
function Fail { param([string]$m) Write-Host "  [FAIL] $m" -ForegroundColor Red; throw $m }
function Need { param([int]$code, [string]$step) if ($code -ne 0) { Fail "$step exited with code $code" } }

# ---- Phase 0: preflight ------------------------------------------------------
Write-Phase 'Phase 0: preflight'
Set-Location $RepoRoot
$cargo = Get-Content (Join-Path $RepoRoot 'Cargo.toml') -Raw
if ($cargo -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { Fail 'workspace version not found in Cargo.toml' }
$Version = $Matches[1]
$Tag = "v$Version"
Write-Ok "Version $Version, tag $Tag"

$branch = (git rev-parse --abbrev-ref HEAD).Trim()
if ($branch -ne 'main') { Fail "on branch '$branch', releases are cut from main" }
Write-Ok 'on main branch'

if ($Publish) {
    $dirty = git status --porcelain
    if ($dirty) { Fail "working tree is dirty:`n$dirty" }
    Write-Ok 'tree clean'

    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Fail 'gh CLI not found' }
    if (git ls-remote --tags origin "refs/tags/$Tag") { Fail "tag $Tag already exists on the remote" }
    
    $prevEap = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
    git fetch -q origin main 2>$null; $fetchCode = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    Need $fetchCode 'git fetch origin main'
    $ahead = git rev-list --count 'origin/main..HEAD'
    if ($ahead -ne '0') { Fail "$ahead local commit(s) not pushed; push main first" }
}
if (-not (Test-Path (Join-Path $RepoRoot 'CHANGELOG_LATEST.md'))) { Fail 'CHANGELOG_LATEST.md missing' }
Write-Ok 'preflight done'

# ---- Phase 1: gates ----------------------------------------------------------
if (-not $SkipGates) {
    Write-Phase 'Phase 1: gates'
    cargo fmt --all --check; Need $LASTEXITCODE 'fmt'
    cargo clippy --workspace --all-targets --all-features -- -D warnings; Need $LASTEXITCODE 'clippy'
    cargo test --workspace; Need $LASTEXITCODE 'tests'
    Write-Ok 'fmt, clippy, tests green'
}

# ---- Phase 2: release build + smoke -----------------------------------------
Write-Phase 'Phase 2: release build and smoke'
# Semantic vault search ships on: the model (about 130 MB) is downloaded on first use only.
cargo build --release --workspace --features wikicraft-mcp/semantic; Need $LASTEXITCODE 'release build'
$app = Join-Path $RepoRoot 'target\release\wikicraft.exe'
$cli = Join-Path $RepoRoot 'target\release\wikicraft-mcp.exe'
foreach ($f in $app, $cli) { if (-not (Test-Path $f)) { Fail "missing build output: $f" } }
& $app --smoke | Out-Null; Need $LASTEXITCODE 'wikicraft --smoke'
& $cli status | Out-Null; Need $LASTEXITCODE 'wikicraft-mcp status'
$init = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2026-07-28","capabilities":{},"clientInfo":{"name":"release-smoke","version":"0"}}}'
$resp = $init | & $cli mcp | Select-Object -First 1
if ($resp -notmatch '"result"') { Fail "MCP initialize returned no result: $resp" }
Write-Ok 'smoke: app --smoke, cli status, MCP initialize'

# ONNX Runtime needs the dynamic C++ runtime, so it cannot be linked in. The installer, the zip
# and the mcpb bring Microsoft's redistributable files, which a fresh Windows lacks.
$vcDir = Get-ChildItem "${env:ProgramFiles}\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT", "${env:ProgramFiles(x86)}\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Parent.Parent.Name } | Select-Object -Last 1
if (-not $vcDir) { Fail 'no Visual Studio VC\Redist folder found (Microsoft C++ runtime files)' }
$vcDlls = @('msvcp140.dll', 'msvcp140_1.dll', 'vcruntime140.dll', 'vcruntime140_1.dll' | ForEach-Object { (Get-Item (Join-Path $vcDir.FullName $_) -ErrorAction Stop).FullName })

# ---- Phase 3: stage artifacts -----------------------------------------------
Write-Phase 'Phase 3: artifacts'
if (Test-Path $Dist) { Remove-Item $Dist -Recurse -Force }
New-Item -ItemType Directory -Force $Dist | Out-Null

# OCR models (deu, eng): installed as tessdata\ beside the exe, and uploaded as plain files for
# people who take the bare exes. Source: WIKICRAFT_TESSDATA or the tesseract-rs build cache.
$TessSrc = if ($env:WIKICRAFT_TESSDATA) { $env:WIKICRAFT_TESSDATA } else { Join-Path $env:APPDATA 'tesseract-rs\tessdata' }
$TessStage = Join-Path $Dist 'tessdata'
New-Item -ItemType Directory -Force $TessStage | Out-Null
foreach ($l in 'deu', 'eng') {
    $m = Join-Path $TessSrc "$l.traineddata"
    if (-not (Test-Path $m)) { Fail "OCR model $l.traineddata not found in $TessSrc (set WIKICRAFT_TESSDATA)" }
    Copy-Item $m $TessStage
}
[IO.File]::WriteAllText((Join-Path $TessStage 'README.txt'), "Tesseract OCR models (deu, eng) from the tesseract-ocr project (github.com/tesseract-ocr), Apache License 2.0.`nWikiCraft looks for this tessdata folder beside wikicraft.exe and wikicraft-mcp.exe.`n", (New-Object Text.UTF8Encoding $false))

# Smoke: a copy of the CLI beside tessdata\ finds the models there (build cache hidden).
$ocrDir = Join-Path $Dist 'ocr-smoke'
New-Item -ItemType Directory -Force $ocrDir | Out-Null
Copy-Item $cli $ocrDir
Copy-Item $TessStage (Join-Path $ocrDir 'tessdata') -Recurse
$savedAppData = $env:APPDATA; $env:APPDATA = $ocrDir
try { $ocr = & (Join-Path $ocrDir (Split-Path -Leaf $cli)) --json docs ocr | ConvertFrom-Json } finally { $env:APPDATA = $savedAppData }
Remove-Item $ocrDir -Recurse -Force
if (-not $ocr.available) { Fail 'OCR smoke: the models beside the exe were not found' }
Write-Ok "OCR models staged and found beside the exe"

$assets = @()
foreach ($f in $app, $cli) {
    $dst = Join-Path $Dist (Split-Path -Leaf $f)
    Copy-Item $f $dst
    Write-Ok "$(Split-Path -Leaf $f): $([math]::Round((Get-Item $dst).Length / 1MB, 1)) MB"
    $assets += $dst
}

# Launcher portable zip: {id}-{version}-windows-x64-portable.zip
$zip = Join-Path $Dist "$RepoName-$Version-windows-x64-portable.zip"
Compress-Archive -Path (@($app, $cli, $TessStage) + $vcDlls) -DestinationPath $zip -Force
Write-Ok "launcher zip: $(Split-Path -Leaf $zip)"
$assets += $zip

if (-not $SkipInstaller) {
    $nsis = Get-Command makensis -ErrorAction SilentlyContinue
    $makensis = if ($nsis) { $nsis.Source } else { Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
    if (-not (Test-Path $makensis)) { Fail 'makensis not found: install NSIS (winget install NSIS.NSIS) or pass -SkipInstaller' }
    $setup = Join-Path $Dist "$RepoName-$Version-setup.exe"
    & $makensis /V2 `
        '/DPRODUCT_NAME=WikiCraft' "/DPRODUCT_ID=$RepoName" "/DPRODUCT_VERSION=$Version" `
        '/DAPP_EXE=wikicraft.exe' '/DCLI_EXE=wikicraft-mcp.exe' `
        "/DBIN_DIR=$(Join-Path $RepoRoot 'target\release')" "/DSRC_DIR=$RepoRoot" "/DOUT_FILE=$setup" `
        "/DEXTRA_DIR=$TessStage" '/DEXTRA_NAME=tessdata' "/DVC_DIR=$($vcDir.FullName)" `
        (Join-Path $RepoRoot 'installer\craft-installer.nsi')
    Need $LASTEXITCODE 'makensis'
    Write-Ok "installer: $(Split-Path -Leaf $setup) ($([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB)"
    $assets += $setup
}

if (-not $SkipMcpb) {
    $bunx = Join-Path $env:USERPROFILE '.bun\bin\bunx.exe'
    if (-not (Test-Path $bunx)) { $g = Get-Command bunx -ErrorAction SilentlyContinue; if ($g) { $bunx = $g.Source } else { Fail 'bunx not found' } }
    $mstage = Join-Path $Dist 'mcpb-stage'
    New-Item -ItemType Directory -Force $mstage | Out-Null
    $manifest = (Get-Content (Join-Path $RepoRoot 'mcpb\manifest.json') -Raw) -replace '__VERSION__', $Version
    [IO.File]::WriteAllText((Join-Path $mstage 'manifest.json'), $manifest, (New-Object Text.UTF8Encoding $false))
    Copy-Item $cli $mstage
    Copy-Item $vcDlls $mstage
    $mcpb = Join-Path $Dist "$RepoName-v$Version.mcpb"
    & $bunx '@anthropic-ai/mcpb' validate (Join-Path $mstage 'manifest.json'); Need $LASTEXITCODE 'mcpb validate manifest'
    & $bunx '@anthropic-ai/mcpb' pack $mstage $mcpb; Need $LASTEXITCODE 'mcpb pack'
    Remove-Item $mstage -Recurse -Force
    Write-Ok "mcpb: $([math]::Round((Get-Item $mcpb).Length / 1MB, 1)) MB"
    $assets += $mcpb
}

foreach ($l in 'deu', 'eng') { $assets += Join-Path $TessStage "$l.traineddata" }

$sums = foreach ($a in $assets) { "{0}  {1}" -f (Get-FileHash $a -Algorithm SHA256).Hash.ToLower(), (Split-Path -Leaf $a) }
$sumFile = Join-Path $Dist 'SHA256SUMS.txt'
[IO.File]::WriteAllText($sumFile, (($sums -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
$assets += $sumFile
$sums | ForEach-Object { Write-Info $_ }

# ---- Phase 4: publish (opt-in) ----------------------------------------------
if ($Publish) {
    Write-Phase "Phase 4: publish $Tag"
    git tag $Tag; Need $LASTEXITCODE 'git tag'
    git push origin $Tag; Need $LASTEXITCODE 'git push tag'
    gh release create $Tag --title "$RepoName $Tag" --notes-file (Join-Path $RepoRoot 'CHANGELOG_LATEST.md'); Need $LASTEXITCODE 'gh release create'
    foreach ($a in $assets) { gh release upload $Tag $a --clobber; Need $LASTEXITCODE "upload $(Split-Path -Leaf $a)" }
    Write-Ok "https://github.com/sandraschi/$RepoName/releases/tag/$Tag"
}
