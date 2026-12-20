# SanaSta (Tauri) 构建脚本
# 用法：右键 → 使用 PowerShell 运行，或在 PowerShell 里：powershell -ExecutionPolicy Bypass -File .\build.ps1
# 前置：Rust（已装）+ Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载（含 Windows SDK）

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$outDir = 'C:\dsh\SanaSta-Tauri'

Write-Host '[1/4] 同步界面文件…' -ForegroundColor Cyan
node "$root\sync-ui.js"

Write-Host '[2/4] 检查工具链…' -ForegroundColor Cyan
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo --version
$vswhere = 'C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path $vswhere) {
  $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
  if ($vs) { Write-Host "  MSVC: $vs" -ForegroundColor Green }
  else { Write-Host '  未检测到 C++ 工具集，请先安装 VS Build Tools 的「使用 C++ 的桌面开发」' -ForegroundColor Yellow }
} else {
  Write-Host '  未找到 vswhere：可能还没装 VS Build Tools' -ForegroundColor Yellow
}

Write-Host '[3/4] cargo build --release（首次约 5–15 分钟）…' -ForegroundColor Cyan
Push-Location "$root\src-tauri"
try { cargo build --release } finally { Pop-Location }

Write-Host '[4/4] 复制产物…' -ForegroundColor Cyan
$exe = "$root\src-tauri\target\release\sanasta.exe"
if (-not (Test-Path $exe)) { throw "构建产物不存在: $exe" }
New-Item -ItemType Directory -Force $outDir | Out-Null
Copy-Item $exe (Join-Path $outDir 'SanaSta.exe') -Force
Copy-Item "$root\src-tauri\icons\icon.ico" (Join-Path $outDir 'SanaSta.ico') -Force
$size = (Get-Item (Join-Path $outDir 'SanaSta.exe')).Length
Write-Host ("完成: {0}\SanaSta.exe  {1:N2} MB" -f $outDir, ($size / 1MB)) -ForegroundColor Green
Write-Host '注意：单文件 exe，没有额外 dll；运行依赖系统 WebView2 运行时（Win10 1903+/Win11 自带）。'
