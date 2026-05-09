# Rendrift GUI

A fast, cross-platform desktop app for the [rendrift.io](https://rendrift.io) media-processing API.

Built with Rust + [egui](https://github.com/emilk/egui) — no Electron, no WebView, native performance on Windows, macOS, and Linux.

## Features

- **Compress, transcode, and convert** video, audio, and images
- **Batch processing** — drop an entire folder and process all files at once
- **Auto-save** results next to your source file with a configurable postfix
- **File browser** — navigate your disk without leaving the app
- **Job history** — track active, completed, and failed jobs; retry failed jobs in one click
- **Light / Dark / System** theme support
- **Keyboard shortcuts** — `Ctrl+O` open file, `Ctrl+Enter` submit
- **Export job history** as CSV
- Settings profiles for multiple API keys / environments

## Download

See the [Releases](https://github.com/slade122/rendrift-gui/releases) page for pre-built binaries.

## Building from source

Requires [Rust](https://rustup.rs) 1.76+.

```sh
git clone https://github.com/slade122/rendrift-gui
cd rendrift-gui
cargo build --release
# binary at target/release/rendrift-gui (or rendrift-gui.exe on Windows)
```

## Usage

1. Create a free account at [rendrift.io](https://rendrift.io)
2. Copy your API key from the dashboard
3. Open the app → paste your key in Settings → Connect
4. Pick a file or folder, choose an operation, and click **Process**

## License

MIT
