param(
    [switch]$Release,
    [string[]]$Targets = @("x86_64-linux-android", "aarch64-linux-android")
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $RepoRoot

$NdkRoot = if ($env:ANDROID_NDK_HOME) {
    $env:ANDROID_NDK_HOME
} else {
    $found = Get-ChildItem "D:\dev\android\ndk" -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
    if (-not $found) { throw "Android NDK not found under D:\dev\android\ndk" }
    $found.FullName
}

$ToolchainBin = Join-Path $NdkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin"
$ArPath = Join-Path $ToolchainBin "llvm-ar.exe"
$ClangExe = Join-Path $ToolchainBin "clang.exe"

$TargetMap = @{
    "x86_64-linux-android"  = @{ Abi = "x86_64";      ClangCmd = (Join-Path $ToolchainBin "x86_64-linux-android24-clang.cmd");  TargetFlag = "--target=x86_64-linux-android24";  EnvKey = "x86_64_linux_android";  CargoKey = "X86_64_LINUX_ANDROID" }
    "aarch64-linux-android" = @{ Abi = "arm64-v8a";   ClangCmd = (Join-Path $ToolchainBin "aarch64-linux-android24-clang.cmd"); TargetFlag = "--target=aarch64-linux-android24"; EnvKey = "aarch64_linux_android"; CargoKey = "AARCH64_LINUX_ANDROID" }
}

$ProfileDir = if ($Release) { "release" } else { "debug" }
$ProfileArgs = if ($Release) { @("--release") } else { @() }

foreach ($t in $Targets) {
    $info = $TargetMap[$t]
    if (-not $info) { throw "Unsupported target: $t" }

    Set-Item -Path "Env:CC_$($info.EnvKey)" -Value $ClangExe
    Set-Item -Path "Env:CFLAGS_$($info.EnvKey)" -Value $info.TargetFlag
    Set-Item -Path "Env:AR_$($info.EnvKey)" -Value $ArPath
    Set-Item -Path "Env:CARGO_TARGET_$($info.CargoKey)_LINKER" -Value $info.ClangCmd

    Write-Host "==> Building libday0_ffi.so for $t ($($info.Abi), $ProfileDir)..."
    if ($Release) {
        & cargo build -p day0-ffi --target $t --release
    } else {
        & cargo build -p day0-ffi --target $t
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed for $t" }

    $SrcSo = Join-Path $RepoRoot "target\$t\$ProfileDir\libday0_ffi.so"
    $DstDir = Join-Path $RepoRoot "mobile\android\app\src\main\jniLibs\$($info.Abi)"
    New-Item -ItemType Directory -Force -Path $DstDir | Out-Null
    Copy-Item $SrcSo (Join-Path $DstDir "libday0_ffi.so") -Force
    $SizeMb = [math]::Round((Get-Item $SrcSo).Length / 1MB, 2)
    Write-Host "    Copied libday0_ffi.so ($SizeMb MB) -> $DstDir"
}
