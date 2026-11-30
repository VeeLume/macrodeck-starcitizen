# Build dist/<id>-<version>.macroDeckPlugin, ready to install in Macro Deck: the same
# `macrodeck-plugin build` the release workflow runs.
# Needs the CLI: dotnet tool install --global MacroDeck.Plugin.Cli --prerelease
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
macrodeck-plugin build --source (Join-Path $root 'bundle') --output (Join-Path $root 'dist') --force
if ($LASTEXITCODE -ne 0) { throw 'macrodeck-plugin build failed' }
