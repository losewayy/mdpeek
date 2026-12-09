# mdpeek

A tiny Markdown viewer and editor for Windows and Linux. It uses the platform webview instead of bundling a browser.

[中文说明](README.zh-CN.md)

![mdpeek on Linux](docs/screenshots/linux-main.png)

## Features

- GFM rendering: headings, tables, task lists, strikethrough, links, images
- Links never take over the window: clicking one (or `Ctrl + click` / middle-click) hands it to the system, `http(s)` to your default browser, a local path to its file association. In-page `#anchors` still scroll in place
- Local images just work: relative paths, subdirectories, `../`, absolute paths and `file:///` are all resolved against the document's own folder
- Mermaid diagrams and code highlighting load only when a document needs them.
- Light / dark theme that follows the system, one key to toggle
- Live reload — the view refreshes itself when the file changes on disk (pair it with Notepad for a zero-friction edit + preview loop)
- Outline sidebar with scroll-spy highlighting
- Source view: peek at the raw Markdown with one key
- Built-in editor: edit the Markdown in place and save with `Ctrl + S` — no round-trip to Notepad
- Toolbar under the title bar: editor / source / outline / on-top / theme / zoom / print, one click away
- Always-on-top, zoom, print / export to PDF, custom context menu
- No Electron: WebView2 on Windows, GTK 3 + WebKitGTK 4.1 on Linux

## Usage

```
# Windows
mdpeek.exe path\to\file.md
# Linux
mdpeek ./notes.md
```

Or select **Open** from the toolbar. Drag and drop is also available.

## Keyboard & menu

Everything is also on the toolbar and in the right-click menu.

| Key | Action |
|---|---|
| `Ctrl + Shift + O` | Open a Markdown file |
| `Ctrl + E` | Toggle the editor |
| `Ctrl + S` | Save (while editing) |
| `Ctrl + O` | Toggle outline sidebar |
| `Ctrl + M` | Toggle Markdown source view |
| `Ctrl + B` | Reveal the file or its containing folder |
| `Ctrl + R` | Reload file |
| `Ctrl + T` | Toggle light / dark theme |
| `Ctrl + P` | Print / export to PDF |
| `Ctrl + 0` / `Ctrl + =` / `Ctrl + -` | Reset / zoom in / zoom out |
| `Ctrl + wheel` | Zoom |
| `Esc` | Leave the editor, close the menu, or collapse the outline |

You can open the document in an external editor from the right-click menu.

## File association (Windows)

```
mdpeek.exe --register     :: make mdpeek the default handler for .md / .markdown (per-user, no admin)
mdpeek.exe --unregister   :: undo it
```

The exe registers its own absolute path, so run it from the folder where you intend to keep it.

## Build

```
cargo build --release
```

Windows: `target/release/mdpeek.exe` requires the system WebView2 runtime.

Linux: install GTK 3 and WebKitGTK 4.1 development headers before building. On Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev xdg-utils
cargo build --release
./target/release/mdpeek ./notes.md
```

The Linux binary uses the system WebKitGTK/GTK libraries at runtime. Windows file association commands are not available on Linux.

Install `fonts-noto-cjk` if your Linux desktop needs Simplified Chinese fonts. mdpeek uses the installed font; it is not bundled.

## Stack

Rust · [wry](https://github.com/tauri-apps/wry) + [tao](https://github.com/tauri-apps/tao) · WebView2 / WebKitGTK · marked · mermaid · highlight.js

## License

MIT — see [LICENSE](LICENSE).
