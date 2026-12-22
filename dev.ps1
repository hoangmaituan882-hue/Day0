<#
.SYNOPSIS
  Day0 极速 UI 开发启动器（增量 dev profile + lld-link + 保存自动热重启窗口）
.EXAMPLE
  .\dev.ps1          # 启动监听模式：保存 crates/ 下任意 .rs 文件自动秒编并重启窗口
  .\dev.ps1 -Once    # 单次极速编译并启动窗口
#>
param(
    [switch]$Once
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

# 自动挂载 Rust 工具链内置的 rust-lld.exe（纯稳定版 Rust 可用、零硬编码路径）
$sysroot = (& rustc --print sysroot).Trim()
$rustLld = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe'
if (Test-Path -LiteralPath $rustLld) {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $rustLld
}

$ExePath = Join-Path $Root 'target\debug\day0.exe'
$script:Child = $null

function Stop-Day0 {
    if ($script:Child -and -not $script:Child.HasExited) {
        try { $null = $script:Child.CloseMainWindow() } catch {}
        Start-Sleep -Milliseconds 250
        if (-not $script:Child.HasExited) {
            try { Stop-Process -Id $script:Child.Id -Force -ErrorAction SilentlyContinue } catch {}
        }
    }
    $script:Child = $null
}

function Build-And-Launch {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Write-Host "[Day0 Dev] 编译中 (lld-link + fast dev)..." -ForegroundColor Cyan
    & cargo build --bin day0
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[Day0 Dev] 编译失败，等待下次保存自动重试..." -ForegroundColor Red
        return $false
    }
    $sw.Stop()
    Stop-Day0
    $script:Child = Start-Process -FilePath $ExePath -PassThru
    Write-Host ("[Day0 Dev] 已刷新窗口 ({0:N2}s) · PID={1}" -f $sw.Elapsed.TotalSeconds, $script:Child.Id) -ForegroundColor Green
    return $true
}

$null = Build-And-Launch
if ($Once) { exit 0 }

Write-Host "[Day0 Dev] 正在监听 crates/ 源码变更（按 Ctrl+C 退出）..." -ForegroundColor DarkGray

$watcher = New-Object System.IO.FileSystemWatcher
$watcher.Path = Join-Path $Root 'crates'
$watcher.Filter = '*.rs'
$watcher.IncludeSubdirectories = $true
$watcher.NotifyFilter = [System.IO.NotifyFilters]::LastWrite -bor [System.IO.NotifyFilters]::FileName
$watcher.EnableRaisingEvents = $true

$script:Dirty = $false
$script:LastChange = [DateTime]::MinValue

$action = {
    $script:Dirty = $true
    $script:LastChange = [DateTime]::UtcNow
}

$subs = @(
    Register-ObjectEvent $watcher Changed -Action $action
    Register-ObjectEvent $watcher Created -Action $action
    Register-ObjectEvent $watcher Renamed -Action $action
)

try {
    while ($true) {
        Start-Sleep -Milliseconds 120
        if ($script:Dirty -and (([DateTime]::UtcNow - $script:LastChange).TotalMilliseconds -ge 260)) {
            $script:Dirty = $false
            $null = Build-And-Launch
        }
    }
} finally {
    foreach ($s in $subs) { Unregister-Event -SubscriptionId $s.Id -ErrorAction SilentlyContinue }
    $watcher.Dispose()
    Stop-Day0
}
