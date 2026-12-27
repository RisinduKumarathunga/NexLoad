# NexLoad browser integration

The builds share background, capture, popup and media controls. Automatic capture is on by default. Use the popup to toggle capture and NexLoad Settings to choose file types.

## Build and install

From the project root, run:

    node browser-extension/build.mjs
    .\browser-extension\scripts\build-release.ps1

Run the installer in src-tauri/target/release/bundle/nsis. It installs the release app and native host together and registers the host for the current user. Uninstall removes registrations owned by that installation.

For testing, load the matching directory under browser-extension/dist:

- Brave, Chrome and Edge — open the browser's extensions page, enable Developer mode and select Load unpacked.
- Firefox — open about:debugging#/runtime/this-firefox, select Load Temporary Add-on and choose dist/firefox/manifest.json. A temporary add-on is removed when Firefox exits. Persistent distribution requires Mozilla signing.

Reload the extension after rebuilding. Chromium development builds use the fixed ID jmkikibijlpcmekananblcbclolgnmli. Firefox uses nexload@desktop.nexload. Store distribution must preserve the configured ID or update the native manifests and host allowlist.

## Registration

The script uses the installed release directory by default. Run:

    .\browser-extension\scripts\browser-integration.ps1 -Action Check
    .\browser-extension\scripts\browser-integration.ps1 -Action Register
    .\browser-extension\scripts\browser-integration.ps1 -Action Unregister

Use -Browser Brave, Chrome, Edge or Firefox to select a browser. Brave and Chrome share the Chrome registry key on the tested Brave installation, so unregistering either removes their shared registration. Use -InstallDirectory for a different installed location. Hosts under target are rejected.

## Behavior and limits

Right-click a link, image or video and select Download with NexLoad. Direct HTTP audio and video sources also have a Download with NexLoad button. Blob sources, streaming manifests, detected encrypted media and YouTube are excluded from these page controls.

The extension checks eligible downloads in the filename hook. NexLoad verifies the response content type, signature and size when available. The browser download is canceled only after verification. Otherwise the extension calls the browser's filename suggestion and records the reason in the popup's last-capture status and local capture log.

The popup shows the desktop connection and direct media observed on the active tab. File type selections sync from NexLoad when an eligible download is checked. The extension uses browser cookie access only for the requested URL. Referer, User-Agent and cookies are passed to NexLoad for that URL. Cookie values are never logged or saved with download history. Requests with cookies or a Referer do not follow redirects, and browser authentication is not retained after restarting NexLoad. POST, blob, single-use and protected downloads may remain in the browser.

The browser controls security prompts. Verification makes a separate request, which can consume a single-use link. Install matching versions of the desktop app and native host before testing capture or connection status.

## Tests

Run node --test browser-extension/tests/*.test.mjs and cargo test --manifest-path src-tauri/Cargo.toml. The isolated Brave checks are node browser-extension/scripts/test-filename-brave.mjs, node browser-extension/scripts/test-popup-brave.mjs and node browser-extension/scripts/test-content-brave.mjs. The filename check enables Brave’s ask-where-to-save preference in its temporary profile. The first two checks require a matching installed native host and desktop app for full connection verification. The older test-capture.mjs harness also tests foreground behavior. It requires the installed release and Brave, and NexLoad must be closed before starting. It creates test downloads in the configured NexLoad download folder and browser download folder. Add --ask after the browser executable and extension directory to test the browser's ask setting.
