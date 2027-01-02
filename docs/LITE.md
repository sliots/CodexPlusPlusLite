# CodexPlusPlus Lite 使用与维护指南

**使用**　[功能范围](#运行范围) · [安装与校验](#安装) · [Scoop](#scoop) · [版本切换](#版本切换)

**维护**　[本地构建](#windows-本地构建) · [启动验收](#本地启动验收) · [同步上游](#跟进上游) · [GitHub Actions](#github-actions) · [发版](#发布-lite)

## 运行范围

Lite 是 [CodexPlusPlus](https://github.com/BigPizzaV3/CodexPlusPlus) 的精简分支，只接入 **Codex**，仍支持第三方模型和订阅账号。

| 范围 | 功能 |
| --- | --- |
| 保留 | 供应商切换与测试、模型上下文窗口、本地网关、会话与用量管理、MCP、Skills、提示词预设、本地拓展、断线恢复、浅色与深色模式。 |
| 移除 | 广告与赞助、皮肤、Agent 协作、应用自更新、多开、远程控制、局域网共享、微信、配置体检、「桌宠与活动」、Claude、Skydive、VS Code 独立接入和其他 Agent 接入。 |

插件和 Skills 仍可单独更新。Lite 只加载 Codex 的活动绑定，保留其他客户端已有的配置与路由组。历史用量按 Codex 过滤，跳过无法区分客户端的小时汇总。

上游已停用 Antigravity 旧版登录，新版需要启动外部 Agent。Lite 从 v2.9.27 起不再提供该订阅，请切换至其他供应商。

### v2.9.33 功能入口

- **首页与本地服务**　首页显示 Codex 状态和今日用量。「本地服务」包含「总览」「服务与接入」「路由」三个页签。「用量」默认显示今天，分列未缓存输入、缓存读取、缓存写入和输出，可切换查看请求日志。
- **原生输入预测（实验）**　在管理器「设置 → Codex → 高级」或 Codex 内「Codex++ 设置 → 输入与发送」打开，同一开关默认关闭。改动后重启 Codex。每次自动预测都会消耗一次供应商请求额度。仅适用于使用 API Key 或自定义供应商的本机会话。已登录 ChatGPT 时，当前会话须使用具有独立凭据的自定义 Responses 供应商。按 Tab 将灰字填入草稿，不会自动发送。开始输入、切换会话或供应商时会取消旧预测。若没有灰字，请检查 Codex「常规」里的显示预测开关。
- **预测选项**　在 Codex 内「输入与发送」中单独开启，默认均关闭。手动刷新可能消耗额度。本机缓存按供应商和会话加密保存未采纳的建议，最多 200 条，无固定过期时间，关闭后已有记录仍保留。精简预测仅适用于管理器托管的单一 Responses 供应商，会额外发送最近 32 轮内的问答摘录（最多 32,000 字），可能计费，无法保证完全脱敏。
- **启动代理**　在「设置 → Codex → 高级」填写不含账号密码的 HTTP(S) 代理地址。完全退出 Codex 后从管理器重启。仅影响 Codex 及其子进程，留空沿用原网络设置。Windows 可单独开启「浏览器工具代理增强」，默认关闭。浏览器工具优先使用启动代理，未填写时尝试环境或系统代理。此开关仅保存在本机。
- **上下文窗口**　在模型菜单点击窗口大小，选择预设或输入具体数值。已有会话从下一轮生效。
- **账号服务离线**　按需开启「账号服务离线时允许个人账号新建聊天」。仅在账号服务连接失败时，已登录的个人 Plus 或 Pro 账号可用仍能连接的供应商新建聊天。登录失效、权限错误和组织工作区不适用。
- **会话恢复**　进入或离开受管聚合时，管理器会先备份并对齐当前会话的本地索引，再恢复连接。该操作与批量供应商同步开关独立，保留原始会话记录。
- **本机会话（含直连）**　在「用量」中展开，按日期、主会话或子代理、模型查看。需先在 Codex 的「Codex++ 设置 → 本地数据权限」开启「本机用量历史」。这也会允许拓展读取工具记录，原文可能含敏感信息，请仅启用可信拓展。
- **共享供应商**　在供应商测试中选择「数字指纹」。采样会向所选模型发请求并消耗额度，评分在本地完成，结果仅供参考。Key 列表可临时停用单个 Key，重启服务后恢复。
- **会话压缩**　在「会话」页预览模型阈值，按需开启「按上报用量判断压缩（实验）」。仅对已经过本地代理的请求生效。
- **最大输出**　在供应商设置中填写默认最大输出 Token 数，单个模型的设置优先。模型组和自动组采用成员中最小的已设上限。
- **原生子代理**　在 Codex 的「Codex++ → 上下文与子代理」设置并发数。Lite 仍不提供跨客户端的 Agent 协作。
- **登录身份**　在「Agent → Codex」选择 ChatGPT 账号或纯 API。可从登录身份或直连供应商目录导入自己的 `auth.json`。使用 ChatGPT 账号时，点「选择项目并新建」可在本地目录开始对话。切回纯 API 时会沿用「解锁更多入口」上次的选择。开启后请从管理器启动 Codex，模型请求仍走所选供应商。
- **额度恢复后自动继续**　默认关闭。开启后，在目标会话的「…」菜单中选择「恢复后自动继续」，并保持 Codex 打开。仅在确认额度恢复后自动发送继续消息，消耗相应额度。连续三次仍因额度不足失败时会暂停。
- **自动组排序**　在「本地服务 → 路由 → 自动组」选择「按供应商顺序同步」。确认后会清除所有自动组的自定义成员顺序，包括当前未显示的记录。手动创建的组保持原样。
- **界面语言**　管理器支持简体中文、繁体中文和英文。Codex 界面可选择不修改、跟随系统、简体中文或繁体中文，修改后请重启 Codex。
- **原生模型 ID**　在「连接与供应商」的聚合模式下，按模型固定供应商或登录账号。带供应商前缀的模型仍可单独选择。
- **网关连接**　在「本地服务 → 服务与接入 → 连接与接入地址」查看 WebSocket 状态。模型组固定策略可选「整个会话固定（重启保留）」或「整个会话固定（长期保留）」。后者在上次回答后的 30 天内优先使用同一成员。
- **SSH 供应商转发**　在「连接与供应商」按需开启。只向已登记且受信任的 Linux 主机转发模型请求，费用计入本机供应商。退出管理器后转发停止。
- **导入设置**　在「设置 → 配置文件」导入备份，核对供应商数量和覆盖范围再确认。若预览后配置发生变化，请重新预览。
- **工具与提示词**　管理 Codex 的 MCP、Skills 和全局提示词预设。通过链接导入时，先核对命令、地址和仓库，再确认写入。应用提示词会备份已有文件，只更新托管段落。
- **动态路由**　在「本地服务 → 路由 → 动态路由」设置和试跑 Codex 规则。其他客户端的专属规则保留在本机。开启意图分类后，部分请求内容会发送给指定的分类模型。
- **请求检查**　在「本地服务 → 服务与接入 → 诊断与导出」开启抓包，在「用量 → 请求日志」查看报文。抓包默认关闭。报文可能包含敏感内容，重放会重新发送请求，可能产生费用。
- **加密快照**　在「设置 → 配置文件」手动同步到 WebDAV 或 S3。请保管好口令。恢复时保留本机其他客户端的绑定和专属路由，沿用本机的请求抓包和遥测设置。
- **记忆模型**　使用全局聚合时，在「本地服务 → 服务与接入 → Codex → 高级」分别选择记忆提取和整合模型。选择「不单独指定」可恢复默认路由。
- **Web 搜索**　在「本地服务 → 服务与接入 → Web 搜索」中配置 Exa 或 Tavily 的 API Key 或环境变量。此功能默认关闭。启用后，Chat Completions 模型发起的原生搜索会把查询词发给所选服务。Responses 的原生搜索仍由上游处理。
- **本地拓展**　点击已安装拓展的卡片查看说明和预览。README 中的远程图片不会自动加载。

### 界面与拓展

- **管理器**　默认展开「Agent → Codex」，「设置」保留独立入口。
- **本地拓展**　「万物皆拓展」仅保留「本地」，移除市场、我发布的、导入 dsh 插件和对话造拓展。停止分发和加载自带的 `agent-pet`、`image-overlay`、`typing-effects`，保留用户拓展。
- **Codex 客户端**　在宽侧栏的「自定义边栏」里可拖动 Codex++ 和原生入口调整顺序。侧栏移除「拓展」和「任务面板」，「工具与关于」移除 Discord 和 Telegram。移除「下一步建议」，本地数据权限和 Hooks 归入「功能」。保留原生插件、回答大纲和提示词增强。

## 安装

在 [Lite 最新正式版](https://github.com/sliots/CodexPlusPlusLite/releases/latest) 选择 Windows x64 安装版 `*-windows-x64-setup.exe`、免安装版 `*-windows-x64.zip` 或 macOS Apple Silicon 版 `*-macos-arm64.dmg`，同时下载该版本的 [SHA-256 校验清单](https://github.com/sliots/CodexPlusPlusLite/releases/latest/download/SHA256SUMS.txt)。

**macOS**　在下载目录运行 `shasum -a 256 CodexPlusPlus-*-macos-arm64.dmg`，核对清单中的同名摘要后打开 DMG。应用使用临时签名，未经 Apple 公证。

**Windows**　从原版或其他版本迁移时，先看[版本切换](#版本切换)。下载 EXE 或 ZIP 后，在下载目录打开 PowerShell，运行以下命令，将输出的 `Hash` 与校验清单中同名文件的摘要对照。

```powershell
Get-ChildItem -File -Filter 'CodexPlusPlus-*-windows-x64*' |
    Get-FileHash -Algorithm SHA256 | Format-List Path, Hash
```

校验一致后运行安装程序，或解压 ZIP 后运行 `codex-plus-plus.exe`。管理器版本显示在「设置 → 关于」的 `Codex++` 旁。

### Scoop

使用 [Scoop](https://scoop.sh/) 安装时，[清单](../bucket/codexplusplus-lite.json)随仓库默认分支更新。

```powershell
scoop install https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json
```

从开始菜单打开 **Codex++ Lite**，或运行 `codexplusplus-lite`。更新或卸载前先从托盘退出管理器。

- `scoop update codexplusplus-lite` 更新应用，保留网关配置。
- `scoop uninstall codexplusplus-lite` 卸载应用，执行与 Windows 安装版相同的清理程序。

### 版本切换

切换前先备份配置。

- **从原版迁移**　Lite 与原版共用默认配置目录。请在原版中断开其他已接管的客户端，再从托盘退出。Lite 不会自动恢复它们的配置。
- **切换到较低版本**　先从托盘退出管理器。安装版可选择原安装目录，ZIP 请解压到新目录。Scoop 用户先确认[在线清单](https://raw.githubusercontent.com/sliots/CodexPlusPlusLite/HEAD/bucket/codexplusplus-lite.json)的 `version` 是目标版本，再运行 `scoop update --force codexplusplus-lite`。

## Windows 本地构建

准备 [Node.js 24 LTS](https://nodejs.org/en/about/previous-releases)、[Rust stable MSVC](https://rust-lang.org/tools/install/)、[Tauri 2 Windows 依赖](https://v2.tauri.app/start/prerequisites/) 和 PowerShell 7.4 或更新版本。切到 `codex/lite` 分支，在仓库根目录执行。

### 测试与构建

```powershell
git switch codex/lite
npm --prefix apps/codex-plus-manager ci
node scripts/assemble-provider-editing.mjs --check
node scripts/assemble-inject-i18n.mjs --check
node scripts/assemble-inject-i18n-tw.mjs --check
node scripts/assemble-renderer-inject.mjs --check
node scripts/assemble-native-browser-inspector.mjs --check
node --test 'assets/inject/*.test.cjs' scripts/tests/check-native-fast.test.cjs
node --test scripts/tests/default-branch.test.cjs scripts/tests/release-lite.test.cjs scripts/tests/release-meta.test.mjs scripts/tests/release-assets.test.mjs scripts/tests/prepare-sherpa-cache.test.cjs
npm --prefix apps/codex-plus-manager run check
npm --prefix apps/codex-plus-manager test
npm --prefix apps/codex-plus-manager run vite:build
```

先生成前端 `dist` 再编译 Tauri。Rust 测试使用串行模式，避免进程环境变量相互干扰。网关测试需要较大的线程栈，下面的命令在当前 PowerShell 会话中为测试线程预留 8 MiB。

```powershell
$env:RUST_MIN_STACK = "8388608"
cargo test --workspace --locked --no-fail-fast -- --test-threads=1
cargo build --locked --release -p codex-plus-manager --bin codex-plus-plus
node scripts/check-lite-build.mjs
./scripts/relaunch-lite.ps1 -SkipBuild
```

Lite 检查会核对 Rust 模块清单、前端文件和程序内嵌的注入脚本，确认原生输入预测脚本及其 Rspack 适配都已打包，并排查已移除的命令和入口。使用自定义目标目录时，向检查脚本传入包含 `codex-plus-plus.d` 和可执行文件的目录。

### 本地启动验收

重启前先从托盘退出旧实例。启动脚本复用 `dist/local-build`，管理器设置保存在 `state`，WebView 数据保存在 `webview`，管理器和启动器分别使用端口 63122、63123。要隔离 Codex 配置，请在启动前另设 `CODEX_HOME`。需要重新构建时运行 `./scripts/relaunch-lite.ps1`。

- [ ] 首页「Agent → Codex」默认展开且可收起，子菜单可用，「设置」单独打开。
- [ ] 首页显示今日用量。「本地服务」的三个页签可切换，切换时侧栏高亮保持在「本地服务」。
- [ ] 「设置 → Codex → 高级」的原生输入预测默认关闭。切换后重新打开设置，确认与 Codex 内的开关一致。暂停内置增强时禁用开关并保留偏好。
- [ ] 未授权本机用量历史时，「用量 → 本机会话（含直连）」显示权限说明。确认本地服务统计与本机会话用量分开显示。
- [ ] 「万物皆拓展」仅显示本地列表，搜索、开关和配置可用。已移除的自带包不出现，用户拓展仍在。Codex 停止且调试端点断开时，热重载禁用，设置仍能保存。
- [ ] 确认 Web 搜索默认关闭，切换提供商后密钥字段彼此独立。为两个记忆阶段分别选择模型，清除其中一个时另一个保持不变。
- [ ] 检查「工具与提示词」仅管理 Codex，动态路由不出现其他客户端。新配置默认不开启请求抓包和 OpenTelemetry 导出。旧快照恢复不能替换其他客户端绑定或开启这两项。
- [ ] 从管理器启动 Codex 后验证热重载。展开和收起侧栏，确认没有「拓展」「任务面板」按钮或悬浮卡片。调整宽侧栏顺序，检查前进、后退及重启后的顺序。检查供应商和原生插件入口。
- [ ] 「工具与关于」没有 Discord、Telegram，注入设置没有「下一步建议」。启用「回答大纲」并重启 Codex，验证分章节回复的大纲跳转。

## 跟进上游

默认分支为 `codex/lite`，`origin` 指向 [sliots/CodexPlusPlusLite](https://github.com/sliots/CodexPlusPlusLite)。若尚未配置 `upstream`，用 `git remote add upstream https://github.com/BigPizzaV3/CodexPlusPlus.git` 添加上游。确认工作区干净后预演合并。

```powershell
git switch codex/lite
git status --short
git pull --ff-only --no-tags origin codex/lite
git fetch --no-tags upstream main
git log --oneline HEAD..upstream/main
git merge-tree --write-tree --name-only --no-messages HEAD upstream/main
```

若 `git log` 没有输出，无需合并。有新提交时，先查看预演列出的冲突路径，再运行 `git merge --no-ff --no-commit upstream/main`。保留双方历史，禁止直接覆盖或重置 Lite 分支。

逐项检查上游新功能。为减少后续冲突，可以保留未启用的上游源码，确保下线模块不进入构建。

| 检查位置 | 合并时确认 |
| --- | --- |
| `crates/codex-plus-core/`、`Cargo.lock` | 不引入远控专用依赖、局域网共享监听器、ClaudeMom 或外部 Agent（如 `agy acp`）。核对模块注册、设置、同步快照、路由及网关绑定，客户端入口只允许 `/gw/codex`。 |
| `apps/codex-plus-manager/src-tauri/`、`scripts/installer/` | 核对命令、启动参数、后台进程和深链。保留供应商、MCP、Skills 和提示词的导入确认，排除换肤和拓展市场等入口。 |
| `apps/codex-plus-manager/src/` | 检查首页、侧栏、路由、托盘和设置。前端测试与类型检查共用 `tsconfig.json` 的排除清单，新测试默认参加。 |
| `bundled_extensions.rs`、`user_scripts.rs` | 检查自带包的分发和加载，防止旧包因文件存在而重新启用，保留同名用户包。 |
| `assets/inject/renderer-inject/manifest.json` | 保持分片顺序，停用项归入 `excluded`，每项只出现一次。另查可独立启动的远控会话、事件分片和任务面板队列（`84-verified-queue.js`）。 |

先解决源码、清单和锁文件冲突，再从分片重新生成产物。

```powershell
npm --prefix apps/codex-plus-manager ci
node scripts/assemble-provider-editing.mjs
node scripts/assemble-inject-i18n.mjs
node scripts/assemble-inject-i18n-tw.mjs
node scripts/assemble-renderer-inject.mjs
node scripts/assemble-native-browser-inspector.mjs
node --test apps/codex-plus-manager/src/lite.test.ts
```

从第一条 `--check` 命令开始完成[测试与构建](#测试与构建)和[本地验收](#本地启动验收)。逐个暂存已核对的文件，执行 `git diff --cached --check` 和 `git status`。本地验证通过后，直接执行 `git commit` 完成合并，用 `git -c push.followTags=false push origin codex/lite` 推送分支。

**推送成功即完成本次同步。** 立即汇报合并提交和本地验证结果，不等待 GitHub CI。

## GitHub Actions

普通分支推送和 PR 不触发 GitHub Actions。同步上游时无需等待 CI 或重试 macOS 打包。

- **发版和补包**　推送 `v*` 标签或手动运行 [Release assets](../.github/workflows/release-assets.yml)，校验标签后并行执行 Windows x64 CI、Windows x64 打包和 macOS ARM64 打包。Windows CI 覆盖前端、注入脚本、工作流、类型检查和 Rust 测试。三个任务均成功后才创建或核对 Release。两个平台均须通过 Lite 检查，且 EXE、ZIP、DMG 齐备后才上传三个包和统一的校验信息。下载复核通过后发布。补包时先备份原附件，上传或复核失败则尝试恢复。
- **macOS ARM64**　发版复用 [macOS ARM64 DMG](https://github.com/sliots/CodexPlusPlusLite/actions/workflows/macos-manual.yml)。工作流在 Ubuntu ARM64 上构建前端，通过 [iDroid](https://github.com/owngoal-dev/xcodebuild-linux-action-arm64) 编译管理器和兼容启动器，回到 Linux 完成 Lite 检查、临时签名和 DMG 打包。也可选择 `codex/lite` 单独手动运行，从 Artifacts 下载 DMG 和校验清单。单独运行不发布 Release，也不更新 Scoop。
  - 维护时，升级 iDroid 需核对工作流中的 Action 提交、Xcode 归档摘要和 `cross_macos` 打包接口。升级 `sherpa-onnx-sys` 后，在 `scripts/installer/macos/prepare-idroid.sh` 更新对应 macOS ARM64 静态库的 SHA-256。
- **临时打包**　手动运行 [Windows CI and manual build](../.github/workflows/pr-build.yml) 可测试并生成临时安装包，不发布 Release。此入口可按名称筛选 Rust 测试。
- **维护**　[发布缓存](../.github/workflows/release-cache.yml)每周预热一次，也可手动运行。[站点部署](../.github/workflows/pages.yml)仅手动触发。

## 发布 Lite

Lite 跟随[上游正式版](https://github.com/BigPizzaV3/CodexPlusPlus/releases/latest)发布，独立维护版本号和标签。

1. 在 `codex/lite` 完成验证并提交功能改动。确认 `origin` 指向 Lite 仓库。常规发版选择高于当前版本且本地和远端均未占用的版本号。
2. 将[更新日志](../CHANGELOG.md)中本次发布的条目整理到 `## X.Y.Z - YYYY-MM-DD` 下。同号上游记录使用 `## 上游 X.Y.Z - YYYY-MM-DD`，避免混入 Lite 发布说明。
3. 将 `X.Y.Z` 替换为目标版本，先运行预览。核对分支、版本文件和说明后，再执行正式命令。

```powershell
node --test scripts/tests/release-lite.test.cjs scripts/tests/release-meta.test.mjs scripts/tests/release-assets.test.mjs
node scripts/release.mjs X.Y.Z --dry-run
```

正式发版执行 `node scripts/release.mjs X.Y.Z`。脚本同步 6 个版本文件，原子推送 `codex/lite` 和 `vX.Y.Z`，不更新 `main`。

### 发布后核对

- [Release assets](../.github/workflows/release-assets.yml) 校验附件后发布。在 [Latest](https://github.com/sliots/CodexPlusPlusLite/releases/latest) 核对版本、Windows 安装程序、ZIP、macOS ARM64 DMG、`SHA256SUMS.txt` 和 `latest.json`。
- 工作流依据正式版的 `latest.json` 更新 [Scoop 清单](../bucket/codexplusplus-lite.json)中的 ZIP 地址和 SHA-256。草稿、预发布和旧版补包不会使清单回退。运行 `git pull --ff-only origin codex/lite` 取回清单提交。
- 更新本指南的[运行范围](#运行范围)，核对[下载链接](#安装)。本指南和两份 README 始终指向 Latest。

### 补包

如需重新构建并补发两个平台的附件，将下面的 `vX.Y.Z` 替换为已存在的 Lite 标签。无需重新打标签。

```powershell
gh workflow run release-assets.yml --repo sliots/CodexPlusPlusLite --ref codex/lite -f tag=vX.Y.Z
```
