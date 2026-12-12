# Lite 分支维护

`codex/lite` 保留 [CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus) 的提交历史。`origin` 指向本仓库，`upstream` 指向原项目。上游的版本号仍是构建基线。升级 Lite 时合并源码并重新构建，应用自身不检查、下载或安装新版本。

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
./scripts/relaunch-lite.ps1 -SkipBuild
```

Tauri 编译时需要前端 `dist` 目录。Rust 测试使用串行模式，避免依赖进程级环境变量的测试相互影响。修改代码后，`./scripts/relaunch-lite.ps1` 可以重新构建并打开本地实例。已有实例运行时先从托盘退出。

脚本把程序放在 `dist/local-build/codex-plus-plus.exe`，把管理器设置和 WebView 数据分别保存在同级 `state`、`webview` 目录，管理器与启动器的单实例端口分别为 63122、63123。直接双击 exe 会使用系统默认环境。若要同时隔离 Codex 的配置，启动脚本前还可以在当前终端设置 `CODEX_HOME`，指向单独的测试目录。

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
| `crates/codex-plus-core/src/lib.rs`、`routes.rs`、`settings.rs` | 下线模块不注册。旧字段不映射到运行时，保存其他设置时保留原有未知字段。 |
| `apps/codex-plus-manager/src-tauri/src/` | 检查命令表、启动参数、后台进程和深链。dsh 和拓展创作共用的 MCP 操作在 `managed_mcp_commands.rs`。 |
| `apps/codex-plus-manager/src/` | 检查首页、侧栏、路由、设置、托盘和启动请求。`tsconfig.json` 的精确排除清单由类型检查和前端测试共用。新测试默认参加。 |
| `assets/inject/renderer-inject/manifest.json` | 保留上游新增的有效分片和相对顺序。停用的独立分片放在 `excluded`，同一文件只能出现一次。 |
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

- Lite 移除广告与赞助预设、Dream Skin、Agent 协作、应用自更新、Codex 多开、远程控制和微信连接。上游的独立源码、示例和历史文档可继续随 Git 同步。未注册的模块不参与桌面构建，停用的独立 Rust 测试和示例放在相应的 `upstream/` 子目录。
- 浅色与深色模式、普通拓展、单实例供应商切换、模型上下文窗口和本地断线恢复继续可用。扩展、插件及 Skills 的更新独立于应用自更新。
- Lite 不清除旧版数据，不卸载第三方脚本，也不改写官方 Codex 自带的功能。用户自己安装的拓展可以提供独立功能。`site/` 中的上游静态站点和历史预览不参与 Tauri 打包。
