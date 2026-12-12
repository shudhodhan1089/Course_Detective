#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidatePattern('\A[A-Za-z0-9_-]{11}\z')]
    [string] $VideoId,

    [switch] $SkipPlayback
)

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'Run this setup on Windows. The playback probe requires the native WebView2 Runtime.'
}

function Update-ProcessPath {
    $pathEntries = $env:Path,
        [Environment]::GetEnvironmentVariable('Path', 'Machine'),
        [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = (($pathEntries -split ';') | Where-Object { $_ } | Select-Object -Unique) -join ';'
}

function Find-Node {
    foreach ($command in Get-Command node.exe -CommandType Application -All -ErrorAction SilentlyContinue) {
        $version = & $command.Source --version
        if ($LASTEXITCODE -eq 0 -and $version -match '^v(\d+)\.' -and [int]$Matches[1] -ge 24) {
            return $command.Source
        }
    }
}

function Find-DotNet10 {
    foreach ($command in Get-Command dotnet.exe -CommandType Application -All -ErrorAction SilentlyContinue) {
        $sdks = & $command.Source --list-sdks
        if ($LASTEXITCODE -ne 0 -or -not ($sdks -match '^10\.')) { continue }

        $runtimes = & $command.Source --list-runtimes
        if ($LASTEXITCODE -eq 0 -and ($runtimes -match '^Microsoft\.WindowsDesktop\.App 10\.')) {
            return $command.Source
        }
    }
}

function Find-WebView2 {
    $client = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $clientKeys = @(
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$client"
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$client"
        "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$client"
    )
    foreach ($path in $clientKeys) {
        $runtime = Get-ItemProperty -LiteralPath $path -Name pv -ErrorAction SilentlyContinue
        $version = $runtime.pv -as [version]
        if ($version -gt [version]'0.0.0.0') { return $version }
    }
}

function Install-WinGetPackage {
    param([string] $PackageId)

    $winget = Get-Command winget.exe -CommandType Application -ErrorAction SilentlyContinue
    if (-not $winget) {
        throw 'Install or update App Installer from Microsoft Store to get WinGet, then reopen PowerShell and rerun this script.'
    }

    Write-Host "Installing $PackageId with WinGet..."
    & $winget.Source install --id $PackageId --exact --source winget --silent --disable-interactivity `
        --accept-package-agreements --accept-source-agreements
    if ($LASTEXITCODE -ne 0) {
        throw "WinGet could not install $PackageId (exit code $LASTEXITCODE). Check the installer output above."
    }
    Update-ProcessPath
}

Push-Location -LiteralPath $PSScriptRoot
try {
    Update-ProcessPath
    $nodePath = Find-Node
    if (-not $nodePath) {
        Install-WinGetPackage 'OpenJS.NodeJS.LTS'
        $nodePath = Find-Node
    }
    if (-not $nodePath) {
        throw 'Node.js 24 or later was not detected. Reopen PowerShell after installation and rerun this script.'
    }

    $dotnetPath = Find-DotNet10
    if (-not $dotnetPath) {
        Install-WinGetPackage 'Microsoft.DotNet.SDK.10'
        $dotnetPath = Find-DotNet10
    }
    if (-not $dotnetPath) {
        throw 'The .NET 10 SDK and Windows Desktop Runtime were not detected. Reopen PowerShell after installation and rerun this script.'
    }

    $webViewVersion = Find-WebView2
    if (-not $webViewVersion -and -not $SkipPlayback) {
        Install-WinGetPackage 'Microsoft.EdgeWebView2Runtime'
        $webViewVersion = Find-WebView2
    }
    if (-not $webViewVersion -and -not $SkipPlayback) {
        throw 'WebView2 Runtime was not detected after installation. Check for a pending Windows restart and rerun this script.'
    }

    Write-Host 'Running transcript tests...'
    & $nodePath --max-old-space-size=64 --test tests/unit/transcript.test.mjs
    if ($LASTEXITCODE -ne 0) { throw "Transcript tests failed (exit code $LASTEXITCODE)." }

    $project = 'execution/phase0/windows/PlaybackProbe.csproj'
    if ($SkipPlayback) {
        & $dotnetPath build $project
        if ($LASTEXITCODE -ne 0) { throw "Playback probe build failed (exit code $LASTEXITCODE)." }
        Write-Host 'Playback probe built. Run again without -SkipPlayback for the native playback test.'
        return
    }

    Write-Host "WebView2 Runtime $webViewVersion detected."
    Write-Host 'In the probe window, click Play test segment. Wait for SEGMENT_PASS in this console, then close the window.'
    $probeArguments = @('run', '--project', $project)
    if ($VideoId) { $probeArguments += @('--', $VideoId) }
    & $dotnetPath @probeArguments
    if ($LASTEXITCODE -ne 0) { throw "Playback probe exited with code $LASTEXITCODE." }
} finally {
    Pop-Location
}
