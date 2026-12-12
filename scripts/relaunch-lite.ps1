#Requires -Version 7.4
# Windows 本地测试实例。沿用固定的 dist/local-build，设置和 WebView 数据跨构建保留。
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$NoOpen
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw '此脚本仅用于 Windows。' }

$root = Split-Path -Parent $PSScriptRoot
$bundle = Join-Path $root 'dist/local-build'
$exe = Join-Path $bundle 'codex-plus-plus.exe'
$state = Join-Path $bundle 'state'

Push-Location -LiteralPath $root
try {
    if (-not $SkipBuild) {
        npm --prefix apps/codex-plus-manager run vite:build
        if ($LASTEXITCODE -ne 0) { throw '管理器前端构建失败。' }
        cargo build --locked --release -p codex-plus-manager --bin codex-plus-plus
        if ($LASTEXITCODE -ne 0) { throw '管理器构建失败。' }
    }

    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    $built = Join-Path $target 'release/codex-plus-plus.exe'
    if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw "找不到构建产物 $built" }
    $running = Get-Process -Name 'codex-plus-plus' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe }
    if ($running) { throw '本地 Lite 正在运行，请先从托盘退出该实例。' }

    $null = New-Item -Path $state -ItemType Directory -Force
    Copy-Item -LiteralPath $built -Destination $exe -Force
    if (-not $NoOpen) {
        # 只给本次启动的子进程设置环境变量，避免改变当前终端或正式安装的配置。
        $environment = @{
            CODEX_PLUS_STATE_DIR = $state
            CODEX_PLUS_GUARD_PORT = $null
            CODEX_PLUS_MANAGER_GUARD_PORT = '63122'
            CODEX_PLUS_LAUNCHER_GUARD_PORT = '63123'
            WEBVIEW2_USER_DATA_FOLDER = Join-Path $bundle 'webview'
        }
        $app = Start-Process -FilePath $exe -WorkingDirectory $bundle -Environment $environment -PassThru
        Write-Output "Lite PID $($app.Id)  $exe"
    }
} finally {
    Pop-Location
}
