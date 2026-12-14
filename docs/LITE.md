# Lite 分支维护

`codex/lite` 保留 [CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus) 的提交历史。`origin` 指向本仓库，`upstream` 指向原项目。Lite 独立维护发布版本号。维护者合并上游源码并重新构建，应用自身不检查、下载或安装新版本。

## 版本切换

[Lite v2.9.12](https://github.com/sliots/CodexPlusPlusLite/releases/tag/v2.9.12) 的版本号与上游正式版对齐，保留了 Lite 后续合入的修复。本版只发布 Windows x64 安装程序和免安装 ZIP，没有 macOS DMG。首次安装请看 [README](../README.md#安装)。

**从 Lite v2.9.13 切换到 v2.9.12** 时，先备份配置并从托盘退出管理器。常规更新可能会跳过较低的版本号。

| 原安装方式 | 切换方法 |
| --- | --- |
| Windows x64 安装版 | 运行 [v2.9.12 安装程序](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64-setup.exe)，选择原安装目录。 |
| 免安装 ZIP | 将 [v2.9.12 ZIP](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/CodexPlusPlus-2.9.12-windows-x64.zip) 解压到新目录，运行其中的 `codex-plus-plus.exe`。 |
| 按 README 通过 Scoop 安装 | 先确认[在线清单](https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json)中的 `version` 为 `2.9.12`，再运行 `scoop update --force codexplusplus-lite`。该命令使用清单当前版本。 |

手动下载后，在下载目录打开 PowerShell，运行下面的命令。将输出的 `Hash` 与 [SHA256SUMS.txt](https://github.com/sliots/CodexPlusPlusLite/releases/download/v2.9.12/SHA256SUMS.txt) 中同名文件的摘要核对，确认一致后再安装或解压。

```powershell
Get-ChildItem -File -Filter 'CodexPlusPlus-2.9.12-windows-x64*' |
    Get-FileHash -Algorithm SHA256 | Format-List Path, Hash
```

启动管理器后，打开「设置 → 关于」，确认 `Codex++` 旁的版本号为 `2.9.12`。下方的「Codex 版本」显示的是客户端版本。

## Windows 本地构建

使用 [Node.js LTS](https://nodejs.org/en/about/previous-releases)、[Rust stable MSVC](https://rust-lang.org/tools/install/) 和 [Tauri 2 的 Windows 构建环境](https://v2.tauri.app/start/prerequisites/)。本地启动脚本使用 PowerShell 7.4 或更新版本。在仓库根目录执行以下命令。

```powershell
git switch codex/lite
npm --prefix apps/codex-plus-manager ci
node scripts/assemble-provider-editing.mjs --check
node scripts/assemble-inject-i18n.mjs --check
node scripts/assemble-renderer-inject.mjs --check
node scripts/assemble-native-browser-inspector.mjs --check
node --test 'assets/inject/*.test.cjs' scripts/tests/check-native-fast.test.cjs
npm --prefix apps/codex-plus-manager run check
npm --prefix apps/codex-plus-manager test
npm --prefix apps/codex-plus-manager run vite:build
cargo test --workspace --locked --no-fail-fast -- --test-threads=1
cargo build --locked --release -p codex-plus-manager --bin codex-plus-plus
node scripts/check-lite-build.mjs
./scripts/relaunch-lite.ps1 -SkipBuild
```

Tauri 编译时需要前端 `dist` 目录。Rust 测试使用串行模式，避免依赖进程级环境变量的测试相互影响。修改代码后，`./scripts/relaunch-lite.ps1` 可以重新构建并打开本地实例。已有实例运行时先从托盘退出。

`node scripts/check-lite-build.mjs` 会检查 Cargo 生成的模块清单、前端文件名和程序内嵌的注入脚本，并查找已下线的命令和入口。合并上游后，用它检查实际构建出的程序。使用自定义目标平台时，可在命令末尾传入含 `codex-plus-plus.d` 和可执行文件的目录。

`./scripts/relaunch-lite.ps1` 把程序放在 `dist/local-build/codex-plus-plus.exe`，把管理器设置和 WebView 数据分别保存在同级 `state`、`webview` 目录，管理器与启动器的单实例端口分别为 63122、63123。直接双击 exe 会使用系统默认环境。若要同时隔离 Codex 的配置，启动脚本前还可以在当前终端设置 `CODEX_HOME`，指向单独的测试目录。

### 本地启动验收

1. 管理器首页的「Agent → Codex」应默认展开。点 Codex 行可收起或展开，点子菜单进入对应页面。「设置」仍然单独打开。
2. 进入「万物皆拓展」，检查「本地」列表和搜索。升级前留下的三个已移除自带包不应出现。不要删除用户的拓展目录。Codex 已停止且调试端点断开时，确认热重载按钮不可用，修改开关和配置仍可保存。启动 Codex 后再检查热重载。
3. 从管理器启动 Codex，检查展开和收起侧栏时都没有「拓展」和「任务面板」按钮或悬浮卡片。打开「Codex++ → 工具与关于」，确认没有 Discord、Telegram 链接。确认供应商页和原生插件入口可用。
4. 在注入设置中确认没有「下一步建议」。启用「回答大纲」后重新启动 Codex，在分章节的回复中检查大纲与跳转。

## GitHub Actions

Lite 的桌面构建目标只有 Windows x64 和 macOS ARM64。Windows x64 负责完整测试和正式版 EXE、ZIP 打包。推送和 PR 触发的 `macOS DMG (arm64)` 任务会构建前端、运行回归测试并检查 Apple Silicon 编译，不生成 DMG。手动运行 `PR build artifacts` 可生成临时签名的 DMG，正式发布 macOS 安装包需另行启用签名和公证。

手动打包和正式发版时，各平台都在打包或上传前对本次构建的程序运行 `scripts/check-lite-build.mjs`。Ubuntu 只处理版本元数据、校验和等辅助任务。

推送时，构建测试和发布缓存预热按各自的文件过滤规则运行，只在仓库当前默认分支执行。图片浮层回归测试和 ClaudeMom 依赖检查仅保留上游工作流文件，不在 Lite 上运行。其他分支可能显示为跳过。只有默认分支写入共享缓存。站点自动部署还要求仓库已启用 GitHub Pages。

更换默认分支无需编辑工作流。PR、定时任务和手动构建保留各自的触发规则。默认分支手动打包时，Windows 和 macOS 使用 `0.0.0-<运行编号>`。正式发版仍由 `v*` 标签触发。

```powershell
node --test scripts/tests/default-branch.test.cjs scripts/tests/release-lite.test.cjs
```

## 发布 Lite

在 `codex/lite` 上准备新版本，确认 `origin` 指向 `sliots/CodexPlusPlusLite`。先提交功能改动，再在 [更新日志](../CHANGELOG.md) 的首个版本条目之前写入 `## X.Y.Z - YYYY-MM-DD` 和 Lite 发布说明。若上游存在同号记录，用 `## 上游 X.Y.Z - YYYY-MM-DD` 区分，避免提取到上游说明。

Lite 跟随[上游正式版](https://github.com/BigPizzaV3/CodexPlusPlus/releases/latest)发版，独立维护版本号。常规发版选择高于当前版本且未占用的版本号。**Lite v2.9.13 的 Release 已撤下，Git 标签仍保留**，后续发版请跳过该标签。先预览，再执行正式命令。

```powershell
node --test scripts/tests/release-lite.test.cjs
node scripts/release.mjs X.Y.Z --dry-run
node scripts/release.mjs X.Y.Z
```

脚本同步 6 处版本，原子推送 `codex/lite` 和 `vX.Y.Z`，不更新 `main`。`Release assets` 按标签构建，校验 Windows x64 安装程序和 ZIP，生成 `SHA256SUMS.txt` 与 `latest.json` 后发布。发布后核对 [Latest](https://github.com/sliots/CodexPlusPlusLite/releases/latest) 的版本和附件，再同步[中文 README](../README.md#安装) 和[英文 README](../README_EN.md#installation) 的下载链接。

macOS 签名发版默认关闭。配齐工作流引用的 Developer ID 和 Apple 公证凭据后，在仓库 Actions 变量中将 `LITE_RELEASE_MACOS` 设为 `true`。启用后还要求 `CodexPlusPlus-<版本>-macos-arm64.dmg` 通过签名和公证校验。补跑时选择 `codex/lite` 上的工作流，并填写已有 Lite 标签，示例命令如下。

```powershell
gh workflow run release-assets.yml --repo sliots/CodexPlusPlusLite --ref codex/lite -f tag=vX.Y.Z -f platform=windows
```

### Scoop

[安装清单](../bucket/codexplusplus-lite.json)使用正式版 Windows x64 ZIP。README 中的安装地址跟随仓库默认分支，Scoop 会记住这个地址。升级时保留网关配置，明确执行 `scoop uninstall codexplusplus-lite` 时才调用与 Windows 安装包相同的卸载清理程序。

Release assets 在正式版发布或补包后核对 GitHub Latest，通过 `scripts/update-scoop.mjs` 从本次 `latest.json` 读取 ZIP 的地址和 SHA-256。清单有变化时，GitHub Actions 仅将该文件提交到默认分支。草稿、预发布和旧版本补跑都不会使清单回退。清单跟踪已发布的文件，不参与打标签前的改号。

发版后在干净的 Lite 分支运行 `git pull --ff-only origin codex/lite` 取回清单提交。若推送清单时恰好有新提交，重新运行失败的收尾任务即可。

## 跟进上游

先确认工作区干净。新克隆只有 `origin` 时，用 `git remote add upstream https://github.com/BigPizzaV3/CodexPlusPlus.git` 添加上游一次。

```powershell
git switch codex/lite
git status --short
git fetch --no-tags upstream main
git log --oneline HEAD..upstream/main
git merge-tree --write-tree --name-only --no-messages HEAD upstream/main
```

最后一条在不改工作区的情况下预演合并。输出的第一行是树对象 ID，其后的文件名是需要处理的冲突。没有待合入的提交就到此为止。有新提交时执行 `git merge --no-ff --no-commit upstream/main`，核对下列位置。

| 位置 | 合并时的检查 |
| --- | --- |
| `crates/codex-plus-core/Cargo.toml`、`Cargo.lock` | 排除仅供远程控制使用的依赖，如手机跨网连接的 `iroh`。远控示例保留在 `examples/upstream/`，避免 Cargo 自动编译。 |
| `crates/codex-plus-core/src/lib.rs`、`routes.rs`、`settings.rs` | 下线模块不注册。旧字段不映射到运行时，保存其他设置时保留原有未知字段。 |
| `crates/codex-plus-core/src/gateway/` | 检查 HTTP 与 WebSocket 路由、配置写入和旧绑定。客户端入口只允许 `/gw/codex`，供应商协议转换继续保留。 |
| `apps/codex-plus-manager/src-tauri/src/` | 检查命令表、启动参数、后台进程和深链。保留供应商导入，排除拓展市场安装、dsh 导入、发布与创作命令。 |
| `apps/codex-plus-manager/src/` | 检查首页、侧栏、路由、设置、托盘和启动请求。`tsconfig.json` 的精确排除清单由类型检查和前端测试共用。新测试默认参加。 |
| `crates/codex-plus-core/src/bundled_extensions.rs`、`user_scripts.rs` | 只加载 Lite 仍分发的自带包。旧包可能留在磁盘上，不能因文件存在就重新启用，也不能误伤同名用户包。 |
| `assets/inject/renderer-inject/manifest.json` | 保留有效分片和相对顺序。停用分片逐个放在 `excluded`，同一文件只能出现一次。远控的会话和事件分片可独立于设置页运行，需一并排除。 |
| `scripts/installer/`、`src-tauri/Info.plist` | 保留 `codexplusplus://` 导入协议，避免重新注册换肤协议。 |

先解决源码、清单和依赖锁文件冲突。重新安装锁文件依赖后，按以下顺序从源码重建生成文件，避免手工拼接产物。

```powershell
npm --prefix apps/codex-plus-manager ci
node scripts/assemble-provider-editing.mjs
node scripts/assemble-inject-i18n.mjs
node scripts/assemble-renderer-inject.mjs
node --test apps/codex-plus-manager/src/lite.test.ts
```

运行上面的完整构建与测试，逐个暂存确认过的文件，检查 `git diff --cached --check` 和 `git status`，最后用 `git commit` 完成合并。只更新 Lite 分支，无需重写上游历史。

## 运行范围

- Lite 仅接入 Codex。客户端列表、会话、MCP、Skills、缓存和网关请求均以 Codex 为范围。已移除配置体检、Claude Code、Claude Desktop、Grok CLI 和「更多 Agent（实验）」等接入入口。上游的独立模块和历史文档保留在源码树中，未注册的模块不参与桌面构建。无需 ClaudeMom 的 Rust 依赖。
- 当前 `codex/lite` 分支默认展开管理器首页的「Agent → Codex」子菜单，设置分类仍在「设置」中。以下界面精简尚未包含在已发布的 v2.9.12 中。
- 「万物皆拓展」只在管理器中提供本地管理，移除市场、我发布的、导入 dsh 插件和对话造拓展。自带包 `agent-pet`、`image-overlay`、`typing-effects` 不再打包或加载。保留本地拓展的开关、配置、热重载和自定义页面。
- 注入后的 Codex 侧栏不再显示「拓展」和「任务面板」。「工具与关于」移除 Discord 社区、Telegram 频道。注入设置中的「本地数据权限」、Hooks 等项目归入「功能」，不再单列「拓展」。移除「下一步建议」，保留「回答大纲」和提示词增强。原生插件入口与本地拓展自行注册的入口继续可用。
- 「桌宠与活动」已移除。旧配置无法再启用桌宠跟随真实鼠标或活动进度条右侧布局。
- 广告与赞助推荐、Dream Skin、Agent 协作、应用自更新、Codex 多开、远程控制和微信连接同样不参与构建。
- 模型供应商独立于客户端接入。Codex 仍可使用兼容上游、第三方模型、供应商测试与订阅账号。Lite 不扫描其他客户端的本机登录信息。旧版已经配置的其他客户端不会自动断开或改写，如要恢复它们的原始配置，请在切换版本前用原版断开。
- 加载网关配置时，只读取 Codex 的活动绑定。保存时会保留其他客户端已有的绑定和路由组。历史用量按 Codex 过滤。某天若有多个客户端共用一份小时汇总，Lite 会跳过无法区分的小时数据。
- 浅色与深色模式、单实例供应商切换、模型上下文窗口和本地断线恢复继续可用。Codex 插件及 Skills 的更新独立于应用自更新。
- Lite 不清除旧版数据，不卸载第三方脚本，也不改写官方 Codex 自带的功能。用户自己安装的拓展可以提供独立功能。`site/` 中的上游静态站点和历史预览不参与 Tauri 打包。
