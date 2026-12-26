# NexLoad browser integration

Chrome and Edge share the fixed development extension ID "jmkikibijlpcmekananblcbclolgnmli". The manifest contains a public key that keeps the unpacked ID stable.

## Installed Windows release

From the project root, run .\browser-extension\scripts\build-release.ps1. The script builds the frontend and release binaries, then creates a per-user NSIS installer under src-tauri/target/release/bundle/nsis. Run that installer to register the native host for Chrome and Edge. The host and NexLoad are installed together. The installer removes its own registration on uninstall.

Build the extension with node browser-extension/build.mjs. In chrome://extensions or edge://extensions, enable Developer mode and load browser-extension/dist/chrome or browser-extension/dist/edge. Reload the extension after rebuilding it.

Right-click an HTTP or HTTPS link, image or video and select Download with NexLoad. The native host starts the installed app when needed and waits for its pipe. Retries use the same request ID to avoid adding the download twice.

If NexLoad cannot confirm the request, the extension shows an error and asks the browser to download the URL. A lost acknowledgment after acceptance can still leave both a NexLoad download and a browser download.

## Local development

Run npm run build, node browser-extension/build.mjs and cargo build --manifest-path src-tauri/Cargo.toml --release --bins. The release app uses the built frontend. A debug app requires the Vite dev server.

For a workspace test registration, run .\browser-extension\scripts\native-host.ps1 -Action Register. It defaults to the release binaries and refuses to replace an installed registration. Remove the workspace registration with -Action Unregister. Use -HostDirectory to select another binary directory.

The host sends HTTP and HTTPS URLs without embedded credentials. It does not send cookies or browser session headers. Automatic capture, Brave and Firefox are planned for later stages.