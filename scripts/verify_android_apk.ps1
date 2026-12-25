param(
    [Parameter(Mandatory = $true)]
    [string]$ApkPath,

    [string]$SoPath = "",

    [double]$MaxSoMb = 3.5,

    [double]$MaxApkMb = 25.0,

    [switch]$RequireReleaseSigning
)

$ErrorActionPreference = "Stop"

$RunningOnWindows = ($PSVersionTable.PSVersion.Major -lt 6) -or $IsWindows
$InvariantCulture = [System.Globalization.CultureInfo]::InvariantCulture

function Fail-Verification {
    param([Parameter(Mandatory = $true)][string]$Message)
    [Console]::Error.WriteLine("[FAIL] $Message")
    exit 1
}

function Format-Mb {
    param([double]$Bytes)
    return [string]::Format($InvariantCulture, "{0:F2}", ($Bytes / 1MB))
}

function Test-ByteSequence {
    param(
        [byte[]]$Haystack,
        [byte[]]$Needle
    )
    if ($null -eq $Haystack -or $null -eq $Needle -or $Needle.Length -eq 0 -or $Haystack.Length -lt $Needle.Length) {
        return $false
    }
    $first = $Needle[0]
    $limit = $Haystack.Length - $Needle.Length
    $pos = 0
    while ($pos -le $limit) {
        $idx = [Array]::IndexOf($Haystack, $first, $pos)
        if ($idx -lt 0 -or $idx -gt $limit) {
            return $false
        }
        $matched = $true
        for ($i = 1; $i -lt $Needle.Length; $i++) {
            if ($Haystack[$idx + $i] -ne $Needle[$i]) {
                $matched = $false
                break
            }
        }
        if ($matched) {
            return $true
        }
        $pos = $idx + 1
    }
    return $false
}

function Get-AndroidSdkRoots {
    $roots = New-Object System.Collections.Generic.List[string]
    foreach ($candidate in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT)) {
        if (-not [string]::IsNullOrWhiteSpace($candidate)) {
            $roots.Add($candidate)
        }
    }
    if ($RunningOnWindows) {
        if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
            $roots.Add((Join-Path $env:LOCALAPPDATA "Android\Sdk"))
        }
        $roots.Add("D:\dev\android")
    } else {
        if (-not [string]::IsNullOrWhiteSpace($env:HOME)) {
            $roots.Add((Join-Path $env:HOME "Android/Sdk"))
        }
        $roots.Add("/usr/local/lib/android/sdk")
    }
    return @($roots | Select-Object -Unique)
}

function Parse-BuildToolsVersion {
    param([string]$Name)
    $numeric = ($Name -split '[- ]')[0]
    try {
        return [version]$numeric
    } catch {
        return [version]"0.0.0.0"
    }
}

function Find-BuildTool {
    param(
        [Parameter(Mandatory = $true)][string]$CommandName,
        [Parameter(Mandatory = $true)][string[]]$FileNames
    )
    $cmd = Get-Command $CommandName -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and -not [string]::IsNullOrWhiteSpace($cmd.Source) -and (Test-Path -LiteralPath $cmd.Source -PathType Leaf)) {
        return $cmd.Source
    }
    foreach ($sdkRoot in (Get-AndroidSdkRoots)) {
        $buildToolsDir = Join-Path $sdkRoot "build-tools"
        if (-not (Test-Path -LiteralPath $buildToolsDir -PathType Container)) {
            continue
        }
        $versions = Get-ChildItem -LiteralPath $buildToolsDir -Directory -ErrorAction SilentlyContinue |
            Sort-Object { Parse-BuildToolsVersion $_.Name } -Descending
        foreach ($verDir in $versions) {
            foreach ($fileName in $FileNames) {
                $candidate = Join-Path $verDir.FullName $fileName
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    return $candidate
                }
            }
        }
    }
    return $null
}

function Invoke-ExternalTool {
    param(
        [Parameter(Mandatory = $true)][string]$ToolPath,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $global:LASTEXITCODE = 0
        $outputLines = & $ToolPath @Arguments 2>&1 | ForEach-Object { $_.ToString() }
        $exitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    return @{
        ExitCode = $exitCode
        Output   = ($outputLines -join "`n")
    }
}

# 1. Verify APK exists and size <= MaxApkMb
if (-not (Test-Path -LiteralPath $ApkPath -PathType Leaf)) {
    Fail-Verification "APK file not found: $ApkPath"
}
$FullApkPath = (Resolve-Path -LiteralPath $ApkPath).Path
$ApkBytes = (Get-Item -LiteralPath $FullApkPath).Length
$ApkMbExact = $ApkBytes / 1MB
$ApkMbText = Format-Mb $ApkBytes
Write-Host "APK: $FullApkPath ($ApkMbText MB / budget $MaxApkMb MB)"
if ($ApkMbExact -gt $MaxApkMb) {
    Fail-Verification "APK size $ApkMbText MB exceeds budget of $MaxApkMb MB."
}

# 2. If SoPath provided, verify it exists and size <= MaxSoMb
if (-not [string]::IsNullOrWhiteSpace($SoPath)) {
    if (-not (Test-Path -LiteralPath $SoPath -PathType Leaf)) {
        Fail-Verification "Shared library not found: $SoPath"
    }
    $FullSoPath = (Resolve-Path -LiteralPath $SoPath).Path
    $SoFileBytes = (Get-Item -LiteralPath $FullSoPath).Length
    $SoFileMbExact = $SoFileBytes / 1MB
    $SoFileMbText = Format-Mb $SoFileBytes
    Write-Host "SO:  $FullSoPath ($SoFileMbText MB / budget $MaxSoMb MB)"
    if ($SoFileMbExact -gt $MaxSoMb) {
        Fail-Verification "libday0_ffi.so size $SoFileMbText MB exceeds budget of $MaxSoMb MB ($FullSoPath)."
    }
}

# 3. Inspect APK archive via System.IO.Compression.ZipFile
if (-not ("System.IO.Compression.ZipFile" -as [type])) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
}

$AllAbis = New-Object System.Collections.Generic.HashSet[string]
$FlutterAbis = New-Object System.Collections.Generic.HashSet[string]
$FfiSoSizes = @{}
[byte[]]$ManifestBytes = $null

$zip = $null
try {
    $zip = [System.IO.Compression.ZipFile]::OpenRead($FullApkPath)
    foreach ($entry in $zip.Entries) {
        $entryName = $entry.FullName -replace '\\', '/'
        if ($entryName -match '^lib/([^/]+)/(.+)$') {
            $abi = $Matches[1]
            $libFile = $Matches[2]
            [void]$AllAbis.Add($abi)
            if ($libFile -eq 'libflutter.so') {
                [void]$FlutterAbis.Add($abi)
            } elseif ($libFile -eq 'libday0_ffi.so') {
                $FfiSoSizes[$abi] = [long]$entry.Length
            }
        } elseif ($entryName -eq 'AndroidManifest.xml') {
            $stream = $entry.Open()
            $ms = New-Object System.IO.MemoryStream
            try {
                $stream.CopyTo($ms)
                $ManifestBytes = $ms.ToArray()
            } finally {
                $ms.Dispose()
                $stream.Dispose()
            }
        }
    }
} catch {
    Fail-Verification "Failed to inspect APK archive '$FullApkPath': $($_.Exception.Message)"
} finally {
    if ($null -ne $zip) {
        $zip.Dispose()
    }
}

$SortedAllAbis = @($AllAbis | Sort-Object)
$SortedFlutterAbis = @($FlutterAbis | Sort-Object)
$SortedFfiAbis = @($FfiSoSizes.Keys | Sort-Object)

Write-Host "ABIs in APK:      $(if ($SortedAllAbis.Count -gt 0) { $SortedAllAbis -join ',' } else { '(none)' })"
Write-Host "Flutter ABIs:     $(if ($SortedFlutterAbis.Count -gt 0) { $SortedFlutterAbis -join ',' } else { '(none)' })"
Write-Host "day0_ffi ABIs:    $(if ($SortedFfiAbis.Count -gt 0) { $SortedFfiAbis -join ',' } else { '(none)' })"

if ($SortedFlutterAbis.Count -eq 0) {
    Fail-Verification "No lib/<abi>/libflutter.so entries found in APK."
}

$MissingFfiAbis = @($SortedFlutterAbis | Where-Object { -not $FfiSoSizes.ContainsKey($_) })
if ($MissingFfiAbis.Count -gt 0) {
    Fail-Verification "ABI parity mismatch: libflutter.so present without libday0_ffi.so for ABI(s): $($MissingFfiAbis -join ', ')."
}

$OrphanFfiAbis = @($SortedFfiAbis | Where-Object { -not $FlutterAbis.Contains($_) })
if ($OrphanFfiAbis.Count -gt 0) {
    Fail-Verification "ABI parity mismatch: orphan libday0_ffi.so packaged without libflutter.so for ABI(s): $($OrphanFfiAbis -join ', ')."
}

$StrayAbis = @($SortedAllAbis | Where-Object { -not $FfiSoSizes.ContainsKey($_) })
if ($StrayAbis.Count -gt 0) {
    Fail-Verification "Stray native library ABI directory present in APK without libday0_ffi.so: $($StrayAbis -join ', ')."
}

if (-not $FfiSoSizes.ContainsKey("arm64-v8a")) {
    Fail-Verification "Required entry lib/arm64-v8a/libday0_ffi.so is missing from APK."
}

$Arm64SoBytes = $FfiSoSizes["arm64-v8a"]
$Arm64SoMbExact = $Arm64SoBytes / 1MB
$Arm64SoMbText = Format-Mb $Arm64SoBytes
Write-Host "APK arm64-v8a libday0_ffi.so: $Arm64SoMbText MB (uncompressed, budget $MaxSoMb MB)"
if ($Arm64SoMbExact -gt $MaxSoMb) {
    Fail-Verification "APK entry lib/arm64-v8a/libday0_ffi.so uncompressed size $Arm64SoMbText MB exceeds budget of $MaxSoMb MB."
}

# 4. Verify android.permission.INTERNET in AndroidManifest.xml
$Aapt2FileNames = if ($RunningOnWindows) { @("aapt2.exe") } else { @("aapt2") }
$Aapt2Path = Find-BuildTool -CommandName "aapt2" -FileNames $Aapt2FileNames
$InternetPermissionOk = $false

if ($Aapt2Path) {
    $aaptResult = Invoke-ExternalTool -ToolPath $Aapt2Path -Arguments @("dump", "permissions", $FullApkPath)
    if ($aaptResult.ExitCode -ne 0) {
        Fail-Verification "aapt2 dump permissions failed (exit $($aaptResult.ExitCode)): $($aaptResult.Output)"
    }
    if ($aaptResult.Output -match "uses-permission:[^\r\n]*android\.permission\.INTERNET") {
        $InternetPermissionOk = $true
        Write-Host "Permission check: android.permission.INTERNET verified via aapt2 ($Aapt2Path)"
    } else {
        Fail-Verification "android.permission.INTERNET is NOT declared in APK manifest (verified via aapt2)."
    }
} else {
    if ($null -eq $ManifestBytes -or $ManifestBytes.Length -eq 0) {
        Fail-Verification "AndroidManifest.xml not found in APK archive (and aapt2 is not installed)."
    }
    $permString = "android.permission.INTERNET"
    $utf16Needle = [System.Text.Encoding]::Unicode.GetBytes($permString)
    $utf8Needle = [System.Text.Encoding]::UTF8.GetBytes($permString)
    if ((Test-ByteSequence -Haystack $ManifestBytes -Needle $utf16Needle) -or
        (Test-ByteSequence -Haystack $ManifestBytes -Needle $utf8Needle)) {
        $InternetPermissionOk = $true
        Write-Host "Permission check: android.permission.INTERNET verified via AndroidManifest.xml binary scan (aapt2 not installed)"
    } else {
        Fail-Verification "android.permission.INTERNET is NOT present in AndroidManifest.xml."
    }
}

if (-not $InternetPermissionOk) {
    Fail-Verification "android.permission.INTERNET verification failed."
}

# 5. Optional release signing verification
if ($RequireReleaseSigning) {
    $ApkSignerFileNames = if ($RunningOnWindows) { @("apksigner.bat", "apksigner.exe") } else { @("apksigner") }
    $ApkSignerPath = Find-BuildTool -CommandName "apksigner" -FileNames $ApkSignerFileNames

    if ($ApkSignerPath) {
        $signResult = Invoke-ExternalTool -ToolPath $ApkSignerPath -Arguments @("verify", "--print-certs", $FullApkPath)
        if ($signResult.ExitCode -ne 0) {
            Fail-Verification "apksigner verify failed (exit $($signResult.ExitCode)): $($signResult.Output)"
        }
        if ($signResult.Output -notmatch "(?i)certificate DN") {
            Fail-Verification "apksigner verify did not report signing certificate DN: $($signResult.Output)"
        }
        if ($signResult.Output -match "(?i)CN\s*=\s*Android Debug" -or $signResult.Output -match "(?i)Android Debug") {
            Fail-Verification "APK is signed with an Android Debug certificate! Release signing is required.`n$($signResult.Output)"
        }
        Write-Host "Signing check:    Release certificate verified via apksigner ($ApkSignerPath)"
    } else {
        $keytoolCmd = Get-Command "keytool" -ErrorAction SilentlyContinue | Select-Object -First 1
        $KeytoolPath = if ($keytoolCmd) { $keytoolCmd.Source } else { $null }
        if (-not $KeytoolPath -and -not [string]::IsNullOrWhiteSpace($env:JAVA_HOME)) {
            $ktName = if ($RunningOnWindows) { "keytool.exe" } else { "keytool" }
            $candidateKt = Join-Path (Join-Path $env:JAVA_HOME "bin") $ktName
            if (Test-Path -LiteralPath $candidateKt -PathType Leaf) {
                $KeytoolPath = $candidateKt
            }
        }
        if (-not $KeytoolPath) {
            Fail-Verification "-RequireReleaseSigning specified, but neither apksigner nor keytool was found."
        }
        $ktResult = Invoke-ExternalTool -ToolPath $KeytoolPath -Arguments @("-J-Duser.language=en", "-J-Duser.country=US", "-printcert", "-jarfile", $FullApkPath)
        if ($ktResult.ExitCode -ne 0) {
            Fail-Verification "keytool -printcert failed (exit $($ktResult.ExitCode)): $($ktResult.Output)"
        }
        if ($ktResult.Output -match "(?i)Not a signed jar file") {
            Fail-Verification "keytool could not verify APK (no v1 signature; install Android build-tools apksigner for v2/v3 verification)."
        }
        if ($ktResult.Output -notmatch "(?i)(Owner|Signer|Subject):") {
            Fail-Verification "keytool did not report a signing certificate: $($ktResult.Output)"
        }
        if ($ktResult.Output -match "(?i)CN\s*=\s*Android Debug" -or $ktResult.Output -match "(?i)Android Debug") {
            Fail-Verification "APK is signed with an Android Debug certificate! Release signing is required.`n$($ktResult.Output)"
        }
        Write-Host "Signing check:    Release certificate verified via keytool ($KeytoolPath)"
    }
}

# 6. Summary
Write-Host ""
Write-Host "APK_SIZE_MB=$ApkMbText"
Write-Host "SO_SIZE_MB=$Arm64SoMbText"
Write-Host "ABIS=$($SortedAllAbis -join ',')"
Write-Host "INTERNET_PERMISSION=OK"
if ($RequireReleaseSigning) {
    Write-Host "RELEASE_SIGNING=OK"
}
Write-Host "APK_VERIFY=PASS"
