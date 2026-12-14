# CodexPlusPlus Lite

[English](README_EN.md) · [最新正式版](https://github.com/sliots/CodexPlusPlusLite/releases/latest) · [更新日志](CHANGELOG.md) · [构建与同步上游](docs/LITE.md)

[CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus) 的精简分支，仅接入 **Codex**。移除了广告、皮肤、应用自更新、远程控制等功能。[完整差异](docs/LITE.md#运行范围)

当前 `codex/lite` 分支默认展开「Agent → Codex」。在管理器的「万物皆拓展 → 本地」管理拓展，注入后的 Codex 侧栏不再显示「拓展」。这些改动尚未包含在下方的 v2.9.12 安装包中。

功能和使用方法见上游的[功能一览](https://github.com/BigPizzaV3/CodexPlusPlus#功能一览)、[快速上手](https://github.com/BigPizzaV3/CodexPlusPlus#快速上手)和[常见问题](https://github.com/BigPizzaV3/CodexPlusPlus#常见问题)。

## 安装

**[Lite v2.9.12](https://github.com/sliots/CodexPlusPlusLite/releases/tag/v2.9.12) · Windows x64** · [安装版 EXE](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64-setup.exe) · [免安装 ZIP](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64.zip) · [SHA-256 校验清单](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/SHA256SUMS.txt)

使用 ZIP 时，解压后运行 `codex-plus-plus.exe`。本版未发布 macOS DMG。

从原版切换前，请先备份配置，在原版中断开其他已接管的客户端并退出。若已安装 Lite v2.9.13，常规更新可能跳过 v2.9.12，请按[版本切换说明](docs/LITE.md#版本切换)操作。

### 通过 [Scoop](https://scoop.sh/) 安装

```powershell
scoop install https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json
```

从开始菜单打开 **Codex++ Lite**，或运行 `codexplusplus-lite`。更新或卸载前先从托盘退出，再运行 `scoop update codexplusplus-lite` 或 `scoop uninstall codexplusplus-lite`。

Copyright © 2026 BigPizzaV3 · [AGPL-3.0-only](LICENSE) · [第三方声明](THIRD_PARTY_NOTICES.md)
