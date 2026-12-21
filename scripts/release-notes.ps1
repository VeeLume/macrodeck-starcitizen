# Writes one version's section of CHANGELOG.md, without its heading, as the text of a release page.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'

$changelog = Get-Content (Join-Path $PSScriptRoot '..\CHANGELOG.md') -Raw
$section = [regex]::Match($changelog, "(?ms)^## $([regex]::Escape($Version))\r?\n(.*?)(?=^## |\z)")
if (-not $section.Success) { throw "CHANGELOG.md has no section '## $Version'." }

# GitHub shows every line break of a release text, so join the wrapped lines.
$text = $section.Groups[1].Value.Trim() -replace '\r?\n(?!\r?\n|\s*(?:- |\d+\. |#))(?<!\n\r?\n)\s*', ' '
Set-Content $Output $text
