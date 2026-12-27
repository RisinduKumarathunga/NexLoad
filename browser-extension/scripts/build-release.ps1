$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "../..")
try {
    $channel = Get-Content "src-tauri/update-channel.json" -Raw | ConvertFrom-Json
    $config = Get-Content "src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
    if ($channel.repository -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' -or [string]::IsNullOrWhiteSpace($config.plugins.updater.pubkey)) {
        throw "Configure the GitHub repository and the updater public key in the app configuration first."
    }
    if ([string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)) {
        throw "Set TAURI_SIGNING_PRIVATE_KEY to the private key path or content."
    }
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "Frontend build failed." }
    cargo build --manifest-path src-tauri/Cargo.toml --release --bins --features tauri/custom-protocol
    if ($LASTEXITCODE -ne 0) { throw "Release build failed." }
    npm run tauri -- bundle --bundles nsis --config src-tauri/tauri.browser-bundle.conf.json
    if ($LASTEXITCODE -ne 0) { throw "Signed installer build failed." }
    & (Join-Path $PSScriptRoot "prepare-update-manifest.ps1")
} finally {
    Pop-Location
}
