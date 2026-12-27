$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path
$channel = Get-Content (Join-Path $root "src-tauri/update-channel.json") -Raw | ConvertFrom-Json
$config = Get-Content (Join-Path $root "src-tauri/tauri.conf.json") -Raw | ConvertFrom-Json
if ($channel.repository -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' -or $config.version -notmatch '^\d+\.\d+\.\d+$') {
    throw "Set a valid owner/repository and a stable application version."
}
$dir = Join-Path $root "src-tauri/target/release/bundle/nsis"
$installers = @(Get-ChildItem -LiteralPath $dir -Filter "NexLoad_$($config.version)_x64-setup.exe" -File)
if ($installers.Count -ne 1) { throw "Expected exactly one x64 NSIS installer for this version." }
$installer = $installers[0]
$signature = (Get-Content -LiteralPath ($installer.FullName + ".sig") -Raw).Trim()
if ([string]::IsNullOrWhiteSpace($signature)) { throw "The updater signature is empty." }
$tag = "v" + $config.version
$url = "https://github.com/$($channel.repository)/releases/download/$tag/" + [Uri]::EscapeDataString($installer.Name)
$manifest = @{
    version = $config.version
    notes = "NexLoad $($config.version)"
    platforms = @{ "windows-x86_64" = @{ url = $url; signature = $signature } }
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $dir "latest.json") -Encoding utf8NoBOM
Write-Output "Prepared latest.json in $dir"
