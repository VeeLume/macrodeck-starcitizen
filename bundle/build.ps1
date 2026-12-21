# Build the plugin for one runtime identifier and leave only its executable in out/<rid>,
# which `macrodeck-plugin build` packs next to manifest.json (see macrodeck-build.json).
param([Parameter(Mandatory)][string]$Rid)
$ErrorActionPreference = 'Stop'

$targets = @{ 'win-x64' = 'x86_64-pc-windows-msvc' }
$target = $targets[$Rid]
if (-not $target) { throw "No Rust target for runtime identifier '$Rid'." }

$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root 'Cargo.toml'
$manifest = Get-Content (Join-Path $PSScriptRoot 'manifest.json') -Raw | ConvertFrom-Json
$exe = Split-Path -Leaf $manifest.entrypoints.$Rid.executable

# Panic messages hold source paths. Leave out this machine's part of them, which has the user's name.
$cargoHome = $env:CARGO_HOME ?? (Join-Path $HOME '.cargo')
$sysroot = rustc --print sysroot
$env:CARGO_ENCODED_RUSTFLAGS = @($cargoHome, $sysroot, $root | ForEach-Object { "--remap-path-prefix=$_=$(Split-Path -Leaf $_)" }) -join [char]0x1f

cargo build --release --locked --target $target --manifest-path $cargoToml
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

# Ask cargo: CARGO_TARGET_DIR or a cargo config may put the build somewhere else.
$metadata = cargo metadata --no-deps --format-version 1 --manifest-path $cargoToml | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }

$out = Join-Path $PSScriptRoot "out\$Rid"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $metadata.target_directory "$target\release\$exe") $out

# The licences that go along with the icons': this plugin's, and those of the libraries built into it.
$licenses = Join-Path $PSScriptRoot 'licenses'
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $licenses 'LICENSE.txt')
& (Join-Path $PSScriptRoot 'licenses.ps1') -Target $target -Output (Join-Path $licenses 'THIRD-PARTY-LICENSES.txt')
