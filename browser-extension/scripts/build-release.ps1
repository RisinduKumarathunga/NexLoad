$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "../..")
try {
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "Frontend build failed." }
    cargo build --manifest-path src-tauri/Cargo.toml --release --bins
    if ($LASTEXITCODE -ne 0) { throw "Release build failed." }
    npm run tauri -- bundle --bundles nsis --config src-tauri/tauri.browser-bundle.conf.json --no-sign
    if ($LASTEXITCODE -ne 0) { throw "Installer build failed." }
} finally {
    Pop-Location
}
