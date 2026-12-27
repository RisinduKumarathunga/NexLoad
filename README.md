# NexLoad

NexLoad is a Windows download manager built with Tauri, Rust and React. It supports queued downloads, pause and resume, browser capture, and direct file links.

## Download

[Download the latest Windows release](https://github.com/RisinduKumarathunga/NexLoad/releases/latest).

## Features

- Download queue with configurable concurrency and speed limits
- Browser integration for Chromium-based browsers and Firefox
- SHA-256 verification and Microsoft Defender scans for completed files
- Optional clipboard prompts, link and text-list drag and drop, and batch ranges
- Windows tray startup and signed application updates when configured

## Development

Install Node.js, Rust 1.94 or newer, and the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/). From the project root, run

```powershell
npm ci
npm run tauri -- dev
```

Run the checks with

```powershell
npm run build
node --test tests/*.test.mjs
node --test browser-extension/tests/*.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

## Windows installer and browser integration

Signed release builds require the updater configuration and signing key described in [the release guide](docs-updates.md). The release script builds the app and native host together and creates an NSIS installer.

For browser extension setup, capture behavior, registration and browser-specific testing, see [Browser integration](browser-extension/README.md). Load the matching extension build and install the matching desktop application and native host.

## License

NexLoad is available under the [MIT License](LICENSE). Dependencies retain their respective licenses.
