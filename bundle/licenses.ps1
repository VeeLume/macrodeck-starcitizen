# Write the licences of every library built into the plugin into one file. Libraries with the
# same text share it.
param([Parameter(Mandatory)][string]$Target, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'

$cargoToml = Join-Path (Split-Path -Parent $PSScriptRoot) 'Cargo.toml'
$metadata = cargo metadata --format-version 1 --locked --filter-platform $Target --manifest-path $cargoToml | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
$tree = cargo tree --locked --target $Target --edges normal --prefix none --format '{p}' --manifest-path $cargoToml
if ($LASTEXITCODE -ne 0) { throw 'cargo tree failed' }
$used = @{}
foreach ($line in $tree) { if ($line -match '^(\S+) v(\S+)') { $used["$($Matches[1]) $($Matches[2])"] = $true } }

function Find-LicenseFile($package) {
    # A library from a git repository can have its licence at the top of that.
    $folder = Split-Path -Parent $package.manifest_path
    foreach ($level in 1..4) {
        $files = @(Get-ChildItem -File $folder | Where-Object Name -Match '^(licen[sc]e|copying|unlicense|notice)' | Sort-Object Name)
        if ($files) {
            # Where MIT is one of the choices, it is the one taken.
            $mit = @($files | Where-Object Name -Match 'mit')
            if ($package.license -match 'MIT' -and $package.license -notmatch 'AND' -and $mit) { return $mit }
            return $files
        }
        if ($package.source -notlike 'git+*' -or (Test-Path (Join-Path $folder '.git'))) { break }
        $folder = Split-Path -Parent $folder
    }
}

$packages = @($metadata.packages | Where-Object { $_.source -and $used["$($_.name) $($_.version)"] } | Sort-Object name, version)
# For one that ships without its licence: the text of another one from the same repository.
$byRepository = @{}
foreach ($package in $packages) {
    $files = Find-LicenseFile $package
    if ($files -and $package.repository -and -not $byRepository[$package.repository]) { $byRepository[$package.repository] = $files }
}

# The licence of a library that declares MIT but ships no text of it.
$mitTerms = ((Get-Content -Raw (Join-Path (Split-Path -Parent $PSScriptRoot) 'LICENSE')) -replace "`r`n", "`n") -replace '(?m)^Copyright.*\n\n', ''

$groups = [ordered]@{}
$own = @()
$missing = @()
foreach ($package in $packages) {
    $files = Find-LicenseFile $package
    if (-not $files -and $package.repository) { $files = $byRepository[$package.repository] }
    if ($files) {
        $text = (($files | ForEach-Object { (Get-Content -Raw $_.FullName).Trim() }) -join "`n`n") -replace "`r`n", "`n"
    } elseif ($package.license -eq 'MIT') {
        $text = "Declared as MIT; its repository holds no licence text. The terms:`n`n$($mitTerms.Trim())"
    } elseif (-not $package.license -and $package.source -like 'git+https://github.com/VeeLume/*') {
        $own += "$($package.name) $($package.source -replace '^git\+|\?.*$', '')"
        continue
    } else {
        $missing += "$($package.name) $($package.version)"
        continue
    }
    if (-not $groups.Contains($text)) { $groups[$text] = @() }
    $groups[$text] += "$($package.name) $($package.version) ($($package.license)) $($package.repository ?? ($package.source -replace '^git\+|\?.*$', ''))".TrimEnd()
}
if ($missing) { throw "No licence text for: $($missing -join ', ')" }

$rule = '=' * 80
$parts = @("Libraries built into the Star Citizen plugin for Macro Deck, with their licences.")
if ($own) { $parts += "By the author of this plugin:`n$($own -join "`n")" }
foreach ($group in $groups.GetEnumerator()) { $parts += "$rule`n$($group.Value -join "`n")`n$rule`n`n$($group.Key)" }
Set-Content -Path $Output -Value ($parts -join "`n`n") -Encoding utf8NoBOM
Write-Host "Licences of $($packages.Count) libraries in $($groups.Count) texts."
