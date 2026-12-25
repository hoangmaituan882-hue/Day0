param(
    [switch]$Release,
    [string[]]$Targets = @("x86_64-linux-android", "aarch64-linux-android")
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$ExpectedNdkVersion = "28.2.13676358"

function Resolve-AndroidNdk {
    foreach ($envVar in @($env:ANDROID_NDK_HOME, $env:ANDROID_NDK_ROOT)) {
        if (-not [string]::IsNullOrWhiteSpace($envVar) -and (Test-Path $envVar)) {
            return (Resolve-Path $envVar).Path
        }
    }
    $sdkRoots = @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path $env:LOCALAPPDATA "Android\Sdk"), "D:\dev\android") |
        Where-Object { -not [string]::IsNullOrWhiteSpace($_) } |
        Select-Object -Unique

    foreach ($sdk in $sdkRoots) {
        $preferred = Join-Path $sdk "ndk\$ExpectedNdkVersion"
        if (Test-Path $preferred) { return (Resolve-Path $preferred).Path }
    }
    foreach ($sdk in $sdkRoots) {
        $ndkParent = Join-Path $sdk "ndk"
        if (Test-Path $ndkParent) {
            $found = Get-ChildItem $ndkParent -Directory -ErrorAction SilentlyContinue |
                Sort-Object {
                    try { [version]$_.Name } catch { [version]"0.0.0.0" }
                } -Descending |
                Select-Object -First 1
            if ($found) {
                Write-Warning "Preferred NDK $ExpectedNdkVersion not found; falling back to $($found.Name)"
                return $found.FullName
            }
        }
    }
    throw "Android NDK not found. Set ANDROID_NDK_HOME / ANDROID_NDK_ROOT or install NDK $ExpectedNdkVersion."
}

$NdkRoot = Resolve-AndroidNdk
$ToolchainBin = Join-Path $NdkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin"
$ArPath = Join-Path $ToolchainBin "llvm-ar.exe"
$ClangExe = Join-Path $ToolchainBin "clang.exe"

foreach ($tool in @($ToolchainBin, $ClangExe, $ArPath)) {
    if (-not (Test-Path $tool)) {
        throw "Required Android NDK tool not found: $tool"
    }
}

$TargetMap = @{
    "x86_64-linux-android"  = @{ Abi = "x86_64";    TargetFlag = "--target=x86_64-linux-android24";  EnvKey = "x86_64_linux_android";  CargoKey = "X86_64_LINUX_ANDROID" }
    "aarch64-linux-android" = @{ Abi = "arm64-v8a"; TargetFlag = "--target=aarch64-linux-android24"; EnvKey = "aarch64_linux_android"; CargoKey = "AARCH64_LINUX_ANDROID" }
}

$NormalizedTargets = @(
    $Targets |
        ForEach-Object { $_ -split ',' } |
        ForEach-Object { $_.Trim() } |
        Where-Object { -not [string]::IsNullOrEmpty($_) }
)
if ($NormalizedTargets.Count -eq 0) {
    throw "No Android build targets specified."
}

$ProfileDir = if ($Release) { "release-mobile" } else { "debug" }
$TargetRoot = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    $env:CARGO_TARGET_DIR
} else {
    Join-Path $RepoRoot "target"
}

Push-Location $RepoRoot
try {
    foreach ($t in $NormalizedTargets) {
        $info = $TargetMap[$t]
        if (-not $info) { throw "Unsupported target: $t" }

        Set-Item -Path "Env:CC_$($info.EnvKey)" -Value $ClangExe
        Set-Item -Path "Env:CFLAGS_$($info.EnvKey)" -Value $info.TargetFlag
        Set-Item -Path "Env:AR_$($info.EnvKey)" -Value $ArPath
        # Invoke clang.exe directly with link-arg target flag (avoids .cmd wrapper quoting failures when NDK path has spaces).
        Set-Item -Path "Env:CARGO_TARGET_$($info.CargoKey)_LINKER" -Value $ClangExe
        $rustflagsKey = "Env:CARGO_TARGET_$($info.CargoKey)_RUSTFLAGS"
        $existingFlags = (Get-Item -Path $rustflagsKey -ErrorAction SilentlyContinue).Value
        $targetLinkArg = "-C link-arg=$($info.TargetFlag)"
        if ([string]::IsNullOrWhiteSpace($existingFlags)) {
            Set-Item -Path $rustflagsKey -Value $targetLinkArg
        } elseif ($existingFlags -notlike "*$($info.TargetFlag)*") {
            Set-Item -Path $rustflagsKey -Value "$existingFlags $targetLinkArg"
        }

        Write-Host "==> Building libday0_ffi.so for $t ($($info.Abi), $ProfileDir)..."
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        try {
            $global:LASTEXITCODE = 0
            if ($Release) {
                & cargo build -p day0-ffi --target $t --profile release-mobile --locked
            } else {
                & cargo build -p day0-ffi --target $t --locked
            }
            $cargoExit = $LASTEXITCODE
        } finally {
            $ErrorActionPreference = $prevEap
        }
        if ($cargoExit -ne 0) { throw "cargo build failed for $t (exit $cargoExit)" }

        $SrcSo = Join-Path $TargetRoot "$t\$ProfileDir\libday0_ffi.so"
        if (-not (Test-Path $SrcSo)) {
            throw "Expected output library not found: $SrcSo"
        }
        $DstDir = Join-Path $RepoRoot "mobile\android\app\src\main\jniLibs\$($info.Abi)"
        New-Item -ItemType Directory -Force -Path $DstDir | Out-Null
        Copy-Item $SrcSo (Join-Path $DstDir "libday0_ffi.so") -Force
        $SizeBytes = (Get-Item $SrcSo).Length
        $SizeMb = [math]::Round($SizeBytes / 1MB, 2)
        Write-Host "    Copied libday0_ffi.so ($SizeMb MB) -> $DstDir"
        if ($Release -and ($SizeBytes -gt [long](3.5 * 1MB))) {
            Write-Warning "libday0_ffi.so ($SizeMb MB) exceeded 3.5 MB size budget!"
        }
    }
} finally {
    Pop-Location
}
