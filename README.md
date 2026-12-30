# Notepads (Rust port)

A native Rust reimplementation of [Notepads](https://github.com/0x7c13/Notepads) (the UWP text editor by Jackie (Jiaqi) Liu, MIT).
It is a single, statically linked, portable `Notepads.exe`: no installer, no runtime, no Store.

The original is C#/XAML/UWP, which cannot be translated mechanically, so this is a feature-level
port built on [egui/eframe](https://github.com/emilk/egui).

## Getting the .exe

1. Push this folder to a GitHub repository.
2. Open **Actions → Build Windows EXE → Run workflow** (it also runs on pushes, PRs and `v*` tags).
3. Download the `Notepads-portable-windows-x64` artifact. Tagged builds also attach `Notepads.exe` to a Release.

Local build on Windows: `rustup target add x86_64-pc-windows-msvc && cargo build --release`.

## Portable mode

Create a folder named `Notepads-data` next to `Notepads.exe` and settings and the session are stored there
(handy for a USB stick). Otherwise they live in `%APPDATA%\Notepads`.

## Features

- Tabs (drag to reorder, middle-click close, context menu), session restore of unsaved tabs, drag and drop, recent files
- Encodings: UTF-8 (± BOM), UTF-16/32 LE/BE, many legacy code pages; auto-detection; reopen/save with encoding
- Line endings CRLF / LF / CR, detected and preserved
- Find / replace (case, whole word, regex, incremental), go to line, insert date/time, search selection on the web
- Auto-indent, Tab/Shift+Tab indent, duplicate line (Ctrl+D), join lines (Ctrl+J), move lines (Alt+Up/Down), smart copy/cut
- Word wrap, line numbers, current-line highlight, zoom (Ctrl+wheel / Ctrl +/-), full screen
- Markdown preview (Alt+P) and "Show changes" side-by-side diff (Alt+D)
- Light/dark/system theme, accent colour, font choice and size, `.LOG` timestamp files, external-change detection

Press F1 for settings; the menu button lists every shortcut.

## Not ported

Printing, UWP jump list / Store / analytics, localization (English only), UTF-7, RTL/LTR flow toggle,
game-bar/compact-overlay mode.

## Status

The editor logic is unit-tested and the UI was exercised on Linux. The Windows build is produced only by the
GitHub workflow and its Windows-specific paths (system font loading, "reveal in Explorer", icon embedding)
have not been run by the author, so please report issues.

License: MIT, see `LICENSE` (original copyright Jackie (Jiaqi) Liu).
