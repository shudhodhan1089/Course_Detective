function Update-ProcessPath {
    $entries = $env:Path,
        [Environment]::GetEnvironmentVariable('Path', 'Machine'),
        [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = (($entries -split ';') | Where-Object { $_ } | Select-Object -Unique) -join ';'
}

function Find-Node {
    param([switch] $RequireNpm)

    foreach ($command in Get-Command node.exe -CommandType Application -All -ErrorAction SilentlyContinue) {
        $npm = Join-Path (Split-Path -Parent $command.Source) 'npm.cmd'
        if ($RequireNpm -and -not (Test-Path -LiteralPath $npm -PathType Leaf)) { continue }
        $version = & $command.Source --version
        if ($LASTEXITCODE -eq 0 -and $version -match '^v(\d+)\.' -and [int]$Matches[1] -ge 24) {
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

function Assert-InstallerExit {
    param([string] $Label, [int] $Code)

    if ($Code -in @(1641, 3010, -1978334967, -1978334966, -1978334965)) {
        throw "$Label requires a Windows restart. Restart Windows and rerun this command."
    }
    if ($Code -ne 0) {
        throw "$Label failed (exit code $Code). Check the installer output above."
    }
}

function Install-WinGetPackage {
    param([string] $PackageId, [string] $InstallerOverride)

    $winget = Get-Command winget.exe -CommandType Application -ErrorAction SilentlyContinue
    if (-not $winget) {
        throw 'Install or update App Installer from Microsoft Store to get WinGet, then reopen PowerShell and rerun this script.'
    }

    $arguments = @('install', '--id', $PackageId, '--exact', '--source', 'winget', '--disable-interactivity',
        '--accept-package-agreements', '--accept-source-agreements')
    if ($InstallerOverride) {
        $arguments += @('--override', $InstallerOverride)
    } else {
        $arguments += '--silent'
    }
    Write-Host "Installing $PackageId with WinGet..."
    & $winget.Source @arguments
    Assert-InstallerExit "WinGet install of $PackageId" $LASTEXITCODE
    Update-ProcessPath
}
