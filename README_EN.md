# CodexPlusPlus Lite

[中文](README.md) · [Latest release](https://github.com/sliots/CodexPlusPlusLite/releases/latest) · [Changelog](CHANGELOG.md) · [Build and sync with upstream](docs/LITE.md)

Lite is a **Codex-only** fork of [CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus). It removes ads, skins, in-app updates, remote control and other integrations. [Full list of differences (Chinese)](docs/LITE.md#运行范围)

On the current `codex/lite` branch, the manager expands **Agent → Codex** by default. Manage local extensions under **Everything is an extension → Local** in the manager. The injected Codex sidebar no longer shows an Extensions button. These changes are pending release and are not included in v2.9.12.

See the upstream [features](https://github.com/BigPizzaV3/CodexPlusPlus/blob/main/README_EN.md#current-features), [quick start](https://github.com/BigPizzaV3/CodexPlusPlus/blob/main/README_EN.md#quick-start) and [FAQ](https://github.com/BigPizzaV3/CodexPlusPlus/blob/main/README_EN.md#faq).

## Installation

**[Lite v2.9.12](https://github.com/sliots/CodexPlusPlusLite/releases/tag/v2.9.12) · Windows x64** · [Installer](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64-setup.exe) · [Portable ZIP](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64.zip) · [SHA-256 checksums](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/SHA256SUMS.txt)

For the portable version, extract the ZIP and run `codex-plus-plus.exe`. This release has no macOS DMG.

Back up your settings before switching. If you use the original app, disconnect other managed clients before quitting it.

If you installed Lite v2.9.13 manually, quit Lite from the system tray. Run the v2.9.12 installer and select the original folder, or extract the ZIP to a new folder.

### Install with [Scoop](https://scoop.sh/)

```powershell
scoop install https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json
```

Open **Codex++ Lite** from the Start menu or run `codexplusplus-lite`. Quit the app from the system tray before running `scoop update codexplusplus-lite` or `scoop uninstall codexplusplus-lite`.

To switch from v2.9.13 with Scoop, quit Lite and check the [live manifest](https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json). If it lists `2.9.12`, run `scoop update --force codexplusplus-lite` to install that version.

Copyright © 2026 BigPizzaV3 · [AGPL-3.0-only](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
