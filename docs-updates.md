# Signed Windows updates

NexLoad uses the official Tauri v2 updater. It checks GitHub Releases on startup and every six hours while running. Users must approve installation. Queued and downloading items block installation, and the backend prevents new queue entries during installation. Paused items and settings remain in the app data directory. The release script retains the browser integration installer hooks.

Existing installations without the updater need one manual installation of a configured release first. Future releases can then be offered in the app.

## One-time setup

1. Install Node.js, Rust 1.94 or newer, the Tauri Windows prerequisites, and GitHub CLI (`gh`). Use PowerShell 7 for the release scripts.
2. Generate a password-protected key outside the repository. Run from the project root in PowerShell:

   ```powershell
   New-Item -ItemType Directory -Force "$HOME\.tauri" | Out-Null
   npm run tauri -- signer generate -w "$HOME\.tauri\nexload.key"
   ```

3. Back up the private key and its password securely. Never commit, upload, or share the private key. Losing it prevents updates to existing installations.
4. Set `repository` in `src-tauri/update-channel.json` to your public GitHub repository, for example `OWNER/NexLoad`. Set `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` to the complete contents of `nexload.key.pub`. Commit these public values. The repository must be public for unauthenticated clients.
5. Authenticate with `gh auth login` and ensure you have release permissions for that repository.

## Publish a release

1. Choose a new version. Update the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Run `npm install --package-lock-only` and `cargo check --manifest-path src-tauri/Cargo.toml` to update lockfiles. Commit the version changes.
2. Set the signing key in the current PowerShell session. Supply the password securely when prompted:

   ```powershell
   $env:TAURI_SIGNING_PRIVATE_KEY = "$HOME\.tauri\nexload.key"
   $secret = Read-Host "Signing key password" -AsSecureString
   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [System.Net.NetworkCredential]::new("", $secret).Password
   .\browser-extension\scripts\build-release.ps1
   Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY
   Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
   ```

3. Create and push a tag matching the version. Replace the example version below with the actual version. Push the commit to the intended repository first.

   ```powershell
   $version = "1.0.1"
   git tag "v$version"
   git push origin "v$version"
   $dir = "src-tauri/target/release/bundle/nsis"
   $exe = "$dir/NexLoad_$($version)_x64-setup.exe"
   $repo = (Get-Content src-tauri/update-channel.json -Raw | ConvertFrom-Json).repository
   gh release create "v$version" $exe "$exe.sig" "$dir/latest.json" --repo $repo --title "NexLoad $version" --notes "NexLoad $version"
   ```

4. Verify the release is published as the latest release and contains the installer, its matching signature, and `latest.json`. Test an older installed build against the new release before wider distribution. Never replace a published installer without regenerating its signature and manifest.

The updater requires signatures and signed version metadata. Use the current project Tauri CLI to build release artifacts. The public key must match the signing key used for every update. Preserve the same application identifier and browser bundle configuration across releases.
