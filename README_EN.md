# CodexPlusPlus Lite

[中文](README.md) · [Build and sync instructions](docs/LITE.md) · [Upstream project](https://github.com/BigPizzaV3/CodexPlusPlus) · [License](LICENSE)

The independent `codex/lite` branch connects **Codex only**. It removes ads and sponsored recommendations, skins, native pet tracking and activity bar overrides, agent collaboration, application updates, multiple Codex instances, remote control, WeChat integration, configuration checks and other client integrations.

Download builds and updates from [Lite Releases](https://github.com/sliots/CodexPlusPlusLite/releases) or [build from source](docs/LITE.md). Lite does not check for updates. Before switching, disconnect any other clients managed by the full edition and back up your settings.

Codex extensions can add controls, commands and model tools. Use the manager to switch between a direct connection and the local gateway. Providers can use OpenAI Responses, Chat Completions, Anthropic Messages or Gemini.

<p align="center">
  <img src="docs/images/readme-preview/extension-chat.png" alt="Real session: in a Codex chat the agent turned the send button into a dog and the context ring into a rainbow progress bar, both live" width="720">
  <br><sub>A real session (in Chinese): two requests, a dog send button, and a rainbow context bar.</sub>
</p>

## Quick Start

Build and run the application using the [Lite guide](docs/LITE.md).

The first launch shows a two-step setup (connect a model, launch Codex). You can skip it and do this yourself:

1. **Add providers** — open **Codex → Connection & providers** and click **Add provider**: paste an API key or sign in to a ChatGPT / GitHub Copilot / SuperGrok subscription; **Import from third party** adds several at once. Model lists and prices are filled in automatically.
2. **Pick a connection** — in Aggregate mode, enable the providers you need and select a default model or group. In Direct mode, click **Use** on a provider.
3. **Launch Codex** — click **Launch Codex** on the Codex page or the start button next to Codex in the sidebar. Settings that rely on injection (most enhancements, Fast unlock) take effect after restarting Codex from Codex++.

The [upstream guide](https://codexpp.cc/guide.html) covers connection options in the full application.

## Current Features

| Area | Capabilities |
| --- | --- |
| Extensions | Add interface controls, commands, model tools and hooks using a `codexpp.json` manifest. |
| Build by chatting | Click **Build by chat** under **Codex → Everything is an extension**, then describe what you want in a Codex chat; the agent inspects the page, writes the extension, hot-reloads, and takes a screenshot. Writes stay in your extensions folder and go through Codex tool approval |
| Extension ecosystem | Featured and official extensions reviewed by Codex++ and pinned to the reviewed commit; community extensions from GitHub repos tagged `codexpp-extension` (capabilities shown before install, disabled by default); one-click publish to GitHub; import DeepSeek Harness (dsh) plugins |
| Aggregate and Direct | Switch modes under **Codex → Connection & providers**. |
| Local service | Review the Codex connection and preview config changes before disconnecting. |
| Routing, accounts and keys | Groups run in order, rotate, by weight, quota first, speed first, or manually, with optional conversation stickiness, and you can see how each request was routed; several accounts or keys per provider (new) with their own assignment mode, 429 cooldown, quota cooldown, 401 disable, and 5xx circuit breaking; optional per-key RPM and concurrency limits |
| Subscriptions and relays | Sign in to ChatGPT, ChatGPT API, GitHub Copilot, and SuperGrok and see remaining quota, a quota timeline, and reset cards; sub2api / new-api relays are detected with their multiplier and balance; Gemini upstreams are supported |
| Usage and request log | Daily cost, tokens, cache hits, and calls broken down by provider or model, plus hourly usage, a heatmap, and subscription quota trends; every request with status, retries, time to first token, tokens, cache, estimated cost, and the failure reason |
| Direct mode | Official login, official login plus API, pure API, and Failover / Model aggregation providers; Responses / Chat Completions; model tests, Provider Doctor, third-party and deep-link imports. **Codex sign-in identity** picks a ChatGPT account, a virtual account (API key with ChatGPT-only entries), or no sign-in |
| Models and context | Per-model context windows, prices, and reasoning levels; `model_catalog_json`; per-provider proxies; image generation models per agent |
| Session management | Browse, export, move and recover local Codex sessions. |
| Codex enhancements | Built-in extensions switched on Codex's own **Codex++** settings page: plugin marketplace and model whitelist handling, session actions, paste fix, dictation with a global hotkey, native composer predictions, conversation width and scroll restore, native Fast unlock, Goals, next-step suggestions, and image overlays |
| Usage status line | Output throughput, cache hit rate, and context usage below the composer, read from local Codex session records |
| Tray panel | Switch models and inspect usage and recent requests |
| Maintenance | Manage MCP, Skills, plugins and user scripts for Codex. Review cache usage for Codex and Codex++. |

Every UI enhancement is independently configurable. Turning off the **Enable built-in extensions** master switch still leaves Codex++ available as a provider and launch manager.

## Screenshots

**Extensions** — featured, community, local extensions, and dsh plugins on one page under **Codex → Everything is an extension**.

<p align="center">
  <img src="docs/images/readme-preview/ext-featured-en.webp" alt="Extensions page: search, the build-by-chat button, and reviewed official and featured extension packages" width="100%">
</p>

<table>
  <tr>
    <td width="50%"><img src="docs/images/readme-preview/ext-community-en.webp" alt="Community extensions: the unreviewed notice and extensions sorted by stars" width="100%"></td>
    <td width="50%"><img src="docs/images/readme-preview/ext-dsh-en.webp" alt="dsh plugins: an imported bundle with each item marked compatible or not" width="100%"></td>
  </tr>
</table>

**Providers** — one list, Aggregate or Direct. In Aggregate each provider has a switch, model groups sit below, and subscriptions show remaining quota while relays show their multiplier and balance.

<p align="center">
  <img src="docs/images/readme-preview/gateway-providers-en.webp" alt="Codex Connection and providers in Aggregate mode: ChatGPT subscription, DeepSeek, Kimi, Zhipu GLM, and two relays each with a switch, then model groups and the Codex sign-in identity" width="100%">
</p>

**Routing** — groups decide which provider goes first, whether a conversation sticks to one, and who takes over on errors. Models offered by several providers are grouped automatically.

<p align="center">
  <img src="docs/images/readme-preview/gateway-routing-en.webp" alt="Routing: a Main coding group in order and a Budget rotation group, each member with quota, last use, and time to first token; automatic groups below" width="100%">
</p>

**Usage and request log**

<p align="center">
  <img src="docs/images/readme-preview/usage-stats-en.webp" alt="Usage statistics: estimated cost, tokens, cache hit rate, calls, a daily stacked bar chart, and a per-provider breakdown" width="100%">
</p>

<p align="center">
  <img src="docs/images/readme-preview/usage-requests-en.webp" alt="Request log: an in-flight request, an automatic retry, a 429 that moved to the next provider, and input, output, cached tokens, and cost" width="100%">
</p>

**Usage status line**

<p align="center">
  <img src="docs/images/usage-statusline.png" alt="Usage status line below the composer: output throughput, cache hit rate, and context usage" width="100%">
</p>

**Agent pet:** an optional clickable desktop pet for Codex that squishes with a sound effect when clicked. Pick an image from the built-in gallery (Fluent Emoji, fetched at runtime) or use your own https image URL, and import your own sounds. You can also pick the “Big fat fish (DeepSeek whale)” pet type, the original usage widget with balance, price and usage statistics, bubble editor and sounds. Turn it on with **Settings** on its row under **Everything is an extension → Local extensions**; see the [Agent pet guide](docs/agent-pet.md) and the [whale widget guide](docs/whale-widget.md).

**Whale widget source and credits:** The original features, complete UI engine, character, built-in sounds and animations come from [MeteorNOX/DeepSeek-Balance-Whale-Widget](https://github.com/MeteorNOX/DeepSeek-Balance-Whale-Widget), adapted here as a built-in Codex++ feature. The Codex desktop architecture also references [Yang-huai406/Codex-Whale-Public](https://github.com/Yang-huai406/Codex-Whale-Public). The upstream [LICENSE](assets/inject/upstream/whale-widget/LICENSE) and [PROVENANCE.md](assets/inject/upstream/whale-widget/PROVENANCE.md) are preserved; the media assets are not claimed as original work by this project.

## Aggregate and Direct

**Aggregate** routes Codex requests through the local service while Codex++ is running. The following model names control routing.

| Form | Goes to |
| --- | --- |
| `deepseek-v4-pro` | Any switched-on provider that offers it; when several do, they form an automatic group and fail over in order |
| `deepseek/deepseek-v4-pro` | Only that provider |
| `group/coding` | A group you created, using the group's routing mode |

Context windows are set per model in the provider details (one click fills them from public model data); a request longer than a provider's window is tried there last. To fall back to direct connections after quitting Codex++, turn on **Restore direct connections when Codex++ exits** under **Local service → Service & Agents**. Codex++ always switches back to direct mode before installing an update.

Select a mode at the top of **Codex → Connection & providers**. Clicking **Use** on a provider in Aggregate mode disconnects the gateway first.

**Direct mode** keeps the original Codex provider setup. Official login, mixed API, and pure API are stored and switched separately:

| Mode | Purpose | Authentication boundary |
| --- | --- | --- |
| Official login | Use only the official ChatGPT / Codex account | Removes custom providers and API keys while preserving official login state |
| Official login + API | Keep official account features and plugins while routing model requests to a compatible API | Stores the key as a provider bearer token, not in pure API `auth.json` |
| Pure API | Use a custom Base URL and key without an official account | Maintains independent `config.toml` and API-key auth without mixing official credentials |
| Failover / Model aggregation provider | Two types: Failover (fail over or rotate across providers) and Model aggregation (bind catalog models to specific members) | Members can be ordinary API providers or signed-in official accounts; Failover supports failover, conversation round-robin, request round-robin, and weighted round-robin |

Each provider can configure Responses or Chat Completions, model lists, a test model, User-Agent, context windows, auto-compact limits, and enabled MCP servers, Skills, and Plugins. Chat Completions can be converted locally into the Responses protocol used by Codex.

Per-model windows accept values such as `1M`, `200K`, or plain integers. Codex++ generates a dedicated `model_catalog_json` for Codex.

With several providers, the model picker gets three columns: favorites and providers, that provider's models, and reasoning effort.

<p align="center">
  <img src="docs/images/readme-preview/model-picker-groups.png" alt="Model picker in three columns: favorites and providers on the left, that provider's models in the middle, reasoning effort on the right" width="560">
</p>

Provider switching saves the current profile before applying the target profile. Real API keys remain local and should never be posted in logs, screenshots, or issues.

## Codex Enhancements

- Session delete, bulk delete, Markdown export, and project move actions.
- Plugin marketplace unlock, plugin auto-expand, and model whitelist handling.
- Plain-text paste and startup acceleration.
- Dictation: use an independent OpenAI-compatible service or the local SenseVoiceSmall INT8 model (downloaded manually from the voice settings and run on-device), then record and insert or send the text.
- Conversation width, scroll restoration, thread IDs, native Fast unlock, and Goals.
- Next-step suggestions: manage toggles, API, model, item count, and timeout together on the Codex++ settings page in Codex.
- Custom image overlays and user scripts.

These are built-in extensions, switched on Codex's own **Codex++** settings page; another extension can take one over. Settings that depend on renderer injection generally require saving and restarting Codex from the Codex++ window.

<p align="center">
  <img src="docs/images/readme-preview/codex-builtins.webp" alt="The Codex++ settings page inside Codex (in Chinese), Models and plugins group: switches for plugin marketplace unlock, model whitelist unlock, forced native Fast and more" width="100%">
</p>

### Use native Fast controls with an API key

**Force unlock native Fast** gives pure API-key setups access to Codex's native **Standard / ⚡ Fast** controls for supported models, using the existing model and reasoning-effort menus.

1. In Codex, open the **Codex++** settings page: make sure **Enable built-in extensions** under General is on, then turn on **Force unlock native Fast** under Models & plugins (disabled by default).
2. Make sure the model declares a Fast service tier. In Direct mode, open that model's settings in **Codex → Connection & providers**, set **Fast (priority) support**, and save the model and provider. In Aggregate mode, a model group supports Fast when every member does.
3. Save the enhancement settings and restart Codex from Codex++. Open the model or reasoning-effort menu and select **⚡ Fast**, or select **Standard** to switch back.

Availability, speed improvements, and pricing depend on the provider. Enabling this feature does not automatically speed up every model. Disable the option and restart Codex to restore its original authentication checks.

## Data Locations

- Codex config: `~/.codex/config.toml`
- Codex auth state: `~/.codex/auth.json`
- Codex local database: prefers `~/.codex/sqlite/*.db`, falls back to legacy `~/.codex/state_5.sqlite`
- Codex++ state and logs: `~/.codex-session-delete/`
- Provider Sync backups: `~/.codex/backups_state/provider-sync`

`~/.codex` above refers to the Codex home directory: it follows the `CODEX_HOME` environment variable when set, and defaults to `.codex` under the user profile otherwise.

## FAQ

### Is it safe to install other people's extensions?

Featured and official extensions are reviewed by Codex++ and install the exact reviewed commit. Community extensions are not reviewed and authors can add any code in a new version: before install you see every capability they declare (background processes, hooks, gateway middleware, model tools, routes, page scripts), and installs start disabled. Only install extensions from authors you trust.

### The Codex++ menu does not appear

Enhancements are only attached to an official app launched from `Codex++`. If you opened Codex yourself from the Dock or Start menu, the Codex row in the sidebar says it is not attached and its button becomes **Restart & attach**; click it. If the menu is still missing, check the detected app path, launch status, and diagnostic logs under **Settings → Codex** (which includes install & maintenance) and **Settings → Logs & Diagnostics**. You can also turn on **Auto-take over Codex** on Home so Codex++ takes over when you open the official app yourself.

### Requests fail after switching providers

In Aggregate mode, click **Test** in the provider row's **⋯** menu: it sends a short request with the model (and key) you pick and shows the status code, time to first token, and the upstream error text. Failed requests under **Usage → Requests** show their reason as well. In Direct mode, run the model test or Provider Doctor from the provider detail page. Verify that the protocol, Base URL, key, and test model match. Pure API and official-login-plus-API use different authentication locations; do not manually copy `auth.json` between them.

### Codex cannot connect after I quit Codex++

Aggregate mode depends on the local gateway. Reopen Codex++ to resume service or enable the option to restore a direct connection on exit.

### Can I use Codex++ with enhancements turned off?

Yes. Turning off the **Enable built-in extensions** master switch and keeping only providers + launch management is a supported, long-term setup.

- **Still works**: providers and the model catalog (written to `model_catalog_json` in `config.toml`, which official Codex reads at startup), protocol conversion and the local service, ChatGPT login plus third-party models, MCP & Skills, usage tracking, and launch management. If a provider needs the local proxy, Codex++ still starts it, but nothing is injected into the Codex window.
- **What you lose**: the in-Codex UI add-ons, such as hot-refreshing and provider grouping in the model picker, hover-to-delete for threads, Markdown export, automatic retry on capacity errors, the Codex++ settings page and extensions inside Codex, and the agent pet. With enhancements off, restart Codex once after adding or removing models in Codex++ so the model list updates.
- **Opening official Codex yourself** from the Start menu or Dock also works: in aggregate mode Codex++ only needs to be running (the local service must be listening); direct providers that do not need the local proxy keep working even after you quit Codex++.

If Codex feels slow, try disabling the agent pet or any installed user scripts and compare performance.

### Which platforms does Lite build for?

Lite builds for Windows x64 and Apple Silicon Macs. Signed macOS releases require Developer ID signing and notarization. Look for the `macos-arm64.dmg` file when available.

## Development

Install Node.js, Rust and the platform build tools for Tauri. From the repository root, run the following commands in PowerShell.

```powershell
npm --prefix apps/codex-plus-manager ci
node scripts/assemble-provider-editing.mjs --check
node scripts/assemble-inject-i18n.mjs --check
node scripts/assemble-renderer-inject.mjs --check
npm --prefix apps/codex-plus-manager run check
npm --prefix apps/codex-plus-manager test
npm --prefix apps/codex-plus-manager run vite:build
cargo test --locked --workspace -- --test-threads=1
cargo build --release --locked -p codex-plus-manager
```

Project structure:

```text
apps/
  codex-plus-launcher/          Embedded launch and injection runtime library
  codex-plus-manager/           Unified Tauri application (codex-plus-plus)
assets/inject/
  renderer-inject.js            Enhancement script injected into Codex
crates/
  codex-plus-core/              Launch, injection, config, update, install, bridge
  codex-plus-data/              Session data, export, Provider Sync
scripts/installer/
  windows/CodexPlusPlus.nsi     Windows NSIS installer
  macos/package-dmg.sh          macOS DMG packager
```

## License

Copyright (C) 2026 BigPizzaV3

CodexPlusPlus is licensed under the [GNU Affero General Public License v3.0](LICENSE), SPDX identifier `AGPL-3.0-only`. Modified versions that are distributed or offered to users over a network must provide the corresponding source code as required by AGPLv3.

The license covers CodexPlusPlus code only. It does not grant rights to OpenAI, ChatGPT, Codex, Anthropic, Claude, xAI, or Grok trademarks, application assets, or other third-party content.

## Compatibility

Codex++ depends on each official app's page structure, CDP behavior, and local data formats. Official app updates may require injection updates. Keep backups before changing provider configuration or local session data.
