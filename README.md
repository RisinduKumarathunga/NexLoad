<div align="center">

<img src="assets/logo.svg" width="120" alt="NexLoad logo">

<img src="assets/banner.svg" alt="NexLoad, a Windows download manager" width="100%">

<br>

<a href="https://github.com/RisinduKumarathunga/NexLoad/releases/latest"><img src="assets/download.svg" width="300" alt="Download latest release"></a>
<br>

![Tauri](https://img.shields.io/badge/Tauri-8b5cf6?style=for-the-badge&logo=tauri&logoColor=white&labelColor=0d1117)
![Rust](https://img.shields.io/badge/Rust-f74c00?style=for-the-badge&logo=rust&logoColor=white&labelColor=0d1117)
![React](https://img.shields.io/badge/React-61dafb?style=for-the-badge&logo=react&logoColor=white&labelColor=0d1117)
[![License](https://img.shields.io/badge/License-MIT-3fb950?style=for-the-badge&labelColor=0d1117)](LICENSE)

**A Windows download manager with queued downloads, pause and resume, browser capture and direct file links.**

</div>

<img src="assets/divider.svg" width="100%" alt="">

## 📸 Screenshots

<p align="center">
  <img src="assets/screenshots/main.png" width="90%" alt="NexLoad main window with download speed graph">
</p>

<p align="center">
  <img src="assets/screenshots/paused.png" width="90%" alt="NexLoad paused downloads view">
</p>

<p align="center">
  <img src="assets/screenshots/all-downloads.png" width="90%" alt="NexLoad list of all downloads">
</p>

<img src="assets/divider.svg" width="100%" alt="">

## ✨ Features

<img src="assets/features.svg" width="100%" alt="Smart queue: Configurable concurrency and speed limits; Browser integration: Automatically captures downloads in Chromium-based browsers and Firefox; File safety: SHA-256 verification and Microsoft Defender scans for completed files; Quick add: Optional clipboard prompts, link and text-list drag and drop, batch ranges; Windows friendly: Tray startup and signed application updates when configured; Multi-connection downloads: up to 8 connections for large files; Lightweight: Tauri and Rust with WebView2; Customizable: capture file types, speed limits, concurrency and auto sorting">

<img src="assets/divider.svg" width="100%" alt="">

## 📥 Installation

**Requirements:** Windows 10 or 11 with Microsoft Edge WebView2.

1. Download the installer from the [latest release](https://github.com/RisinduKumarathunga/NexLoad/releases/latest).
2. Run it and follow the setup steps.
3. Open NexLoad, click **Add URL** and paste a download link.

To capture downloads from your browser, see [Browser integration](browser-extension/README.md).

<img src="assets/divider.svg" width="100%" alt="">

## 🛠️ Development

Install Node.js, Rust 1.94 or newer, and the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/). From the project root, run:

```powershell
npm ci
npm run tauri -- dev
```

<details>
<summary><b>🧪 Run the checks</b></summary>

```powershell
npm run build
node --test tests/*.test.mjs
node --test browser-extension/tests/*.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

</details>

<img src="assets/divider.svg" width="100%" alt="">

## 📦 Windows installer and browser integration

Signed release builds require the updater configuration and signing key described in [the release guide](docs-updates.md). The release script builds the app and native host together and creates an NSIS installer.

For browser extension setup, capture behavior, registration and browser-specific testing, see [Browser integration](browser-extension/README.md). Load the matching extension build and install the matching desktop application and native host.

<img src="assets/divider.svg" width="100%" alt="">

## 🐞 Issues and contributing

Found a bug or have an idea? [Open an issue](https://github.com/RisinduKumarathunga/NexLoad/issues) with your Windows version, NexLoad version and steps to reproduce it. Pull requests are welcome.

<img src="assets/divider.svg" width="100%" alt="">

## 📄 License

NexLoad is available under the [MIT License](LICENSE). Dependencies retain their respective licenses.

<a href="https://github.com/RisinduKumarathunga"><img src="assets/footer.svg" width="100%" alt="Developed by Risindu Kumarathunga"></a>
