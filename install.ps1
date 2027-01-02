# Copyright (c) 2026 twelve-months
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
}

if (-not [Environment]::Is64BitOperatingSystem) {
    throw '32-bit Windows is not supported. Use 64-bit Windows or install from source via Cargo.'
}

$Repo = if ($env:WORDSTAT_REPO) { $env:WORDSTAT_REPO } else { 'twelve-months/yandex-wordstat-mcp' }
$RawVersion = $env:WORDSTAT_VERSION
if ($env:WORDSTAT_INSTALL_DIR) {
    $InstallDir = $env:WORDSTAT_INSTALL_DIR
} elseif ($env:LOCALAPPDATA) {
    $InstallDir = Join-Path $env:LOCALAPPDATA 'wordstat\bin'
} else {
    throw 'LOCALAPPDATA is unset and WORDSTAT_INSTALL_DIR was not provided.'
}
$ModifyPath = if ($env:WORDSTAT_MODIFY_PATH) { $env:WORDSTAT_MODIFY_PATH } else { '1' }

function Resolve-LatestTag {
    param([string]$Repository)

    $LatestUrl = "https://github.com/$Repository/releases/latest"
    $Resolved = $null
    try {
        $Req = [System.Net.WebRequest]::Create($LatestUrl)
        if ($Req -is [System.Net.HttpWebRequest]) {
            $Req.AllowAutoRedirect = $true
            $Req.UserAgent = 'wordstat-installer'
        }
        $Resp = $Req.GetResponse()
        try {
            $FinalUri = $Resp.ResponseUri.AbsoluteUri
        } finally {
            $Resp.Close()
        }
        $Candidate = ($FinalUri.TrimEnd('/') -split '/')[-1]
        if ($Candidate -match '^v\d+') {
            $Resolved = $Candidate
        }
    } catch {
        $Resolved = $null
    }

    if (-not $Resolved) {
        $ApiUrl = "https://api.github.com/repos/$Repository/releases/latest"
        $Headers = @{
            Accept       = 'application/vnd.github+json'
            'User-Agent' = 'wordstat-installer'
        }
        $Release = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers
        if ($Release.tag_name -and ($Release.tag_name -match '^v\d+')) {
            $Resolved = [string]$Release.tag_name
        }
    }

    if (-not $Resolved) {
        throw "Could not resolve latest release tag for $Repository."
    }
    return $Resolved
}

if ($RawVersion) {
    $Tag = if ($RawVersion.StartsWith('v')) { $RawVersion } else { "v$RawVersion" }
    if ($Tag -notmatch '^v\d+') {
        throw "Invalid WORDSTAT_VERSION '$RawVersion' (expected e.g. 0.1.0 or v0.1.0)."
    }
} else {
    $Tag = Resolve-LatestTag -Repository $Repo
}

$Target = 'x86_64-pc-windows-msvc'
$Asset = "wordstat-$Tag-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"

$TmpDir = Join-Path ([IO.Path]::GetTempPath()) ('wordstat-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir $Asset
    $SumsPath = Join-Path $TmpDir 'SHA256SUMS.txt'
    $ExtractDir = Join-Path $TmpDir 'extract'

    Write-Host "Downloading $Asset ($Tag)..."
    Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $ArchivePath -UseBasicParsing
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing

    $ActualSha = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $ExpectedSha = $null
    foreach ($Line in (Get-Content -Path $SumsPath)) {
        $Trimmed = $Line.Trim()
        if ($Trimmed -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
            if ($Matches[2].Trim() -eq $Asset) {
                $ExpectedSha = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }

    if (-not $ExpectedSha) {
        throw "Checksum entry for $Asset not found in SHA256SUMS.txt."
    }
    if ($ActualSha -ne $ExpectedSha) {
        throw "SHA-256 mismatch for $Asset (expected $ExpectedSha, got $ActualSha)."
    }

    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    $SourceExe = Get-ChildItem -Path $ExtractDir -Filter 'wordstat.exe' -Recurse | Select-Object -First 1
    if (-not $SourceExe) {
        throw 'Extracted archive did not contain wordstat.exe.'
    }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $DestExe = Join-Path $InstallDir 'wordstat.exe'
    try {
        Copy-Item -Path $SourceExe.FullName -Destination $DestExe -Force
    } catch {
        throw "Failed to write $DestExe (if an MCP client or terminal is currently running wordstat.exe, close it and retry): $($_.Exception.Message)"
    }

    if ($ModifyPath -ne '0') {
        $NormalizedInstall = $InstallDir.TrimEnd('\')
        $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        $ExistingEntries = @()
        if ($UserPath) {
            $ExistingEntries = $UserPath -split ';' | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' }
        }
        $HasEntry = $false
        foreach ($Entry in $ExistingEntries) {
            if ($Entry.TrimEnd('\').Equals($NormalizedInstall, [System.StringComparison]::OrdinalIgnoreCase)) {
                $HasEntry = $true
                break
            }
        }
        if (-not $HasEntry) {
            $NewUserPath = if ($UserPath -and $UserPath.Trim() -ne '') {
                "$($UserPath.TrimEnd(';'));$InstallDir"
            } else {
                $InstallDir
            }
            [Environment]::SetEnvironmentVariable('Path', $NewUserPath, 'User')
            Write-Host "Added $InstallDir to User PATH (open a new terminal or restart your MCP client to pick it up)."
        }

        $SessionHasEntry = $false
        if ($env:Path) {
            foreach ($Entry in ($env:Path -split ';')) {
                if ($Entry.Trim().TrimEnd('\').Equals($NormalizedInstall, [System.StringComparison]::OrdinalIgnoreCase)) {
                    $SessionHasEntry = $true
                    break
                }
            }
        }
        if (-not $SessionHasEntry) {
            $env:Path = if ($env:Path) { "$InstallDir;$env:Path" } else { $InstallDir }
        }
    }

    Write-Host "Installed wordstat to $DestExe"
    & $DestExe --version
} finally {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $TmpDir
}
