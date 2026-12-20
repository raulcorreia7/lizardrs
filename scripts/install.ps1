[CmdletBinding()]
param(
    [string]$Version = $env:LIZARDRS_VERSION,
    [string]$InstallDir = $(if ($env:LIZARDRS_INSTALL_DIR) { $env:LIZARDRS_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\lizardrs\bin" }),
    [switch]$WithLibrary
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$Repo = "raulcorreia7/lizardrs"
$Target = "x86_64-pc-windows-msvc"

if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -ne "AMD64") {
    throw "Unsupported architecture '$env:PROCESSOR_ARCHITECTURE'; prebuilt Windows packages require x64."
}

if (-not $Version) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "lizardrs-install" } -UseBasicParsing
    $Version = $release.tag_name
}
if (-not $Version) {
    throw "Could not determine the latest lizardrs release tag. Set LIZARDRS_VERSION or pass -Version."
}
if (-not $Version.StartsWith("v")) {
    $Version = "v$Version"
}

$Archive = "lizardrs-$Version-$Target.zip"
$Base = if ($env:LIZARDRS_DOWNLOAD_BASE) {
    $env:LIZARDRS_DOWNLOAD_BASE.TrimEnd("/")
} else {
    "https://github.com/$Repo/releases/download/$Version"
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("lizardrs-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TempDir -Force | Out-Null
try {
    $ArchivePath = Join-Path $TempDir $Archive
    $SumsPath = Join-Path $TempDir "SHA256SUMS.txt"
    Invoke-WebRequest -Uri "$Base/$Archive" -OutFile $ArchivePath -UseBasicParsing
    Invoke-WebRequest -Uri "$Base/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing

    $Line = Get-Content -Path $SumsPath |
        Where-Object { $_ -match "\s+\*?$([regex]::Escape($Archive))$" } |
        Select-Object -First 1
    if (-not $Line) {
        throw "No checksum entry for $Archive in SHA256SUMS.txt"
    }
    $Expected = (($Line -split "\s+")[0]).ToLowerInvariant()
    $Actual = (Get-FileHash -Algorithm SHA256 -Path $ArchivePath).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
        throw "Checksum mismatch for $Archive"
    }

    Expand-Archive -Path $ArchivePath -DestinationPath $TempDir -Force
    $Root = Join-Path $TempDir "lizardrs-$Version-$Target"
    $LizardrsExe = Join-Path $Root "bin\lizardrs.exe"
    $BenchExe = Join-Path $Root "bin\lizardrs-bench.exe"
    if (-not (Test-Path $LizardrsExe) -or -not (Test-Path $BenchExe)) {
        throw "Archive did not contain bin\lizardrs.exe and bin\lizardrs-bench.exe"
    }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    Copy-Item -Path $LizardrsExe -Destination (Join-Path $InstallDir "lizardrs.exe") -Force
    Copy-Item -Path $BenchExe -Destination (Join-Path $InstallDir "lizardrs-bench.exe") -Force

    if ($WithLibrary) {
        $InstallRoot = Split-Path -Parent $InstallDir
        $LibDir = if ($env:LIZARDRS_LIB_DIR) { $env:LIZARDRS_LIB_DIR } else { Join-Path $InstallRoot "lib" }
        $IncludeDir = if ($env:LIZARDRS_INCLUDE_DIR) { $env:LIZARDRS_INCLUDE_DIR } else { Join-Path $InstallRoot "include" }
        New-Item -ItemType Directory -Path $LibDir, $IncludeDir -Force | Out-Null
        Copy-Item -Path (Join-Path $Root "lib\lizardrs.lib") -Destination (Join-Path $LibDir "lizardrs.lib") -Force
        Copy-Item -Path (Join-Path $Root "include\lizardrs.h") -Destination (Join-Path $IncludeDir "lizardrs.h") -Force
        Write-Host "Installed static library to $LibDir and header to $IncludeDir"
    }

    Write-Host "Installed lizardrs and lizardrs-bench to $InstallDir"
    $PathEntries = ($env:PATH -split [System.IO.Path]::PathSeparator)
    if ($PathEntries -notcontains $InstallDir) {
        Write-Host "Add $InstallDir to your PATH if it is not already included."
    }
} finally {
    if (Test-Path $TempDir) {
        Remove-Item -Path $TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
