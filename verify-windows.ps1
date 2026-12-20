#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch] $NoLaunch,
    [switch] $BuildInstaller,
    [switch] $IncludePlaybackProbe,
    [switch] $FinalProduct
)

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw 'Run this verifier in 64-bit x64 PowerShell on Windows.'
}
if ($FinalProduct) { $BuildInstaller = $true }
$buildProfile = if ($FinalProduct) { 'release' } else { 'debug' }

. (Join-Path $PSScriptRoot 'execution\windows\prerequisites.ps1')

function Invoke-Check {
    param([string] $Label, [string] $Program, [string[]] $Arguments)

    Write-Host "Running $Label..."
    $previousErrorPreference = $ErrorActionPreference
    try {
        # Windows PowerShell treats redirected native stderr as PowerShell errors.
        $ErrorActionPreference = 'Continue'
        & $Program @Arguments 2>&1 | ForEach-Object { Write-Host ([string]$_) }
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousErrorPreference
    }
    if ($code -ne 0) { throw "$Label failed (exit code $code)." }
}

function Find-VisualStudio {
    param([string] $Component)

    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
        $arguments = @('-latest', '-products', '*', '-version', '[17.1,)', '-property', 'installationPath')
        if ($Component) { $arguments += @('-requires', $Component) }
        & $vswhere @arguments | Select-Object -First 1
    }
}

function Test-WindowsBuildEnvironment {
    if ($env:VSCMD_ARG_TGT_ARCH -notin @('x64', 'amd64') -or -not $env:WindowsSdkDir -or -not $env:WindowsSDKVersion) {
        return $false
    }
    $sdkVersion = $env:WindowsSDKVersion.TrimEnd([char[]]'\/')
    $header = Join-Path $env:WindowsSdkDir "Include\$sdkVersion\um\Windows.h"
    $library = Join-Path $env:WindowsSdkDir "Lib\$sdkVersion\um\x64\Kernel32.Lib"
    return ((Test-Path -LiteralPath $header -PathType Leaf) -and
        (Test-Path -LiteralPath $library -PathType Leaf) -and
        [bool](Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue) -and
        [bool](Get-Command link.exe -CommandType Application -ErrorAction SilentlyContinue))
}

function Import-VisualStudioEnvironment {
    param([string] $Installation)

    if (-not $Installation) { return }
    $developerShell = Join-Path $Installation 'Common7\Tools\Launch-VsDevShell.ps1'
    if (Test-Path -LiteralPath $developerShell -PathType Leaf) {
        & $developerShell -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Host
    }
}

function Initialize-WindowsBuildTools {
    $compiler = 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64'
    $existing = Find-VisualStudio -Component $compiler
    if (-not (Test-WindowsBuildEnvironment) -and $existing) {
        try {
            Import-VisualStudioEnvironment $existing
        } catch {
            Write-Host "The existing Visual Studio environment could not be initialized. $($_.Exception.Message)"
        }
    }
    if (Test-WindowsBuildEnvironment) { return }

    $components = "--add Microsoft.VisualStudio.Workload.VCTools --add $compiler --add Microsoft.VisualStudio.Component.Windows11SDK.26100"
    if (-not $existing) { $existing = Find-VisualStudio }
    if ($existing) {
        $installer = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\setup.exe'
        if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) {
            throw 'The Visual Studio Installer is missing. Repair it and rerun this script.'
        }
        Write-Host 'Adding the C++ compiler and Windows SDK to the existing Visual Studio installation...'
        $process = Start-Process -FilePath $installer -ArgumentList "modify --installPath `"$existing`" --quiet --norestart $components" -Wait -PassThru
        Assert-InstallerExit 'Visual Studio component setup' $process.ExitCode
    } else {
        Install-WinGetPackage 'Microsoft.VisualStudio.2022.BuildTools' "--quiet --wait --norestart $components"
    }
    Import-VisualStudioEnvironment (Find-VisualStudio -Component $compiler)
    if (-not (Test-WindowsBuildEnvironment)) {
        throw 'The C++ compiler or Windows SDK could not be loaded. Reopen PowerShell after installation and rerun this script.'
    }
}

function Find-Rustup {
    $command = Get-Command rustup.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }
    $cargoDirectory = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $path = Join-Path $cargoDirectory 'bin\rustup.exe'
    if (Test-Path -LiteralPath $path -PathType Leaf) { return $path }
}

function Initialize-Rust {
    param([string] $Toolchain, [version] $MinimumVersion)

    $rustup = Find-Rustup
    if (-not $rustup) {
        Write-Host 'Installing the Rustup launcher first. The compiler download will run visibly in this window.'
        Install-WinGetPackage 'Rustlang.Rustup' '-y --default-toolchain none'
        $rustup = Find-Rustup
    }
    if (-not $rustup) { throw 'Rustup was not detected after installation. Reopen PowerShell and rerun this script.' }

    $env:Path = "$(Split-Path -Parent $rustup);$env:Path"
    $toolchains = & $rustup toolchain list
    if ($LASTEXITCODE -ne 0) { throw 'Rustup could not list the available toolchains.' }
    if (-not ($toolchains -match "^$([regex]::Escape($Toolchain))(?:\s|$)")) {
        Invoke-Check 'Rust MSVC compiler download and installation' $rustup @('toolchain', 'install', $Toolchain, '--profile', 'minimal', '--no-self-update')
    }
    $env:RUSTUP_TOOLCHAIN = $Toolchain
    $versionLine = & $rustup run $Toolchain rustc --version
    if ($LASTEXITCODE -ne 0 -or $versionLine -notmatch '^rustc (\d+\.\d+\.\d+)') {
        throw 'Rustup could not start the Windows MSVC compiler.'
    }
    if ([version]$Matches[1] -lt $MinimumVersion) {
        Invoke-Check 'Rust update required by the desktop app' $rustup @('update', $Toolchain, '--no-self-update')
    }
    $modules = & $rustup component list --installed --toolchain $Toolchain
    if ($LASTEXITCODE -ne 0) { throw 'Rustup could not list installed components.' }
    $missing = @(@('rustfmt', 'clippy') | Where-Object { -not ($modules -match "^$_(?:-|$)") })
    if ($missing.Count -gt 0) {
        Invoke-Check 'Rust formatting and lint tools' $rustup (@('component', 'add', '--toolchain', $Toolchain) + $missing)
    }
    Invoke-Check 'Rust version' $rustup @('run', $Toolchain, 'rustc', '--version')
}

$logDirectory = Join-Path $PSScriptRoot ('.tmp\windows-verification\' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null
$logFile = Join-Path $logDirectory 'verification.log'
$summaryFile = Join-Path $logDirectory 'summary.json'
$report = [ordered]@{
    result = 'FAIL'
    stage = 'prerequisites'
    buildInstaller = [bool]$BuildInstaller
    buildProfile = $buildProfile
    productVersion = $null
    windowsVersion = [Environment]::OSVersion.Version.ToString()
    architecture = $env:PROCESSOR_ARCHITECTURE
    webView2Version = $null
    installer = $null
    playback = 'not_requested'
    appLaunch = 'not_requested'
    desktopInteractions = 'not_run'
    hostedChecks = 'not_run'
    installedAppAcceptanceGuide = 'docs/installed-app-acceptance.md'
    hostedAcceptanceGuide = 'docs/macos-phase-3-4-acceptance.md'
}
Start-Transcript -LiteralPath $logFile | Out-Null
Push-Location -LiteralPath $PSScriptRoot
try {
    if ($FinalProduct) {
        $report.stage = 'release_configuration'
        if ($env:COUSREDETECTIVE_SUPABASE_PROJECT_REF -cnotmatch '^[a-z0-9]{20}$' -or
            $env:COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY -cnotmatch '^sb_publishable_[a-zA-Z0-9_-]{1,240}$') {
            throw 'Set the managed cloud project reference and publishable key in the build environment. See README.md.'
        }
        $env:COUSREDETECTIVE_REQUIRE_MANAGED_CLOUD = '1'
    }
    $target = 'x86_64-pc-windows-msvc'
    $desktop = Join-Path $PSScriptRoot 'apps\desktop'
    $config = Get-Content -Raw -LiteralPath (Join-Path $desktop 'src-tauri\tauri.conf.json') | ConvertFrom-Json
    $report.productVersion = $config.version
    $manifest = Join-Path $desktop 'src-tauri\Cargo.toml'
    $cargoConfig = Get-Content -Raw -LiteralPath $manifest
    if ($cargoConfig -notmatch '(?m)^rust-version\s*=\s*"([^"]+)"') {
        throw 'The desktop Cargo.toml must specify its minimum Rust version.'
    }
    $minimumRust = [version]$Matches[1]

    Update-ProcessPath
    $node = Find-Node -RequireNpm
    if (-not $node) {
        Install-WinGetPackage 'OpenJS.NodeJS.LTS'
        $node = Find-Node -RequireNpm
    }
    if (-not $node) { throw 'Node.js 24 or later with npm is required. Reopen PowerShell after installation and rerun.' }
    $npm = Join-Path (Split-Path -Parent $node) 'npm.cmd'
    $env:Path = "$(Split-Path -Parent $node);$env:Path"
    $webView = Find-WebView2
    if (-not $webView) {
        Install-WinGetPackage 'Microsoft.EdgeWebView2Runtime'
        $webView = Find-WebView2
    }
    if (-not $webView) { throw 'The WebView2 Runtime installation could not be verified. Restart Windows if prompted and rerun.' }
    $report.webView2Version = $webView.ToString()

    Write-Host "Windows $($report.windowsVersion), architecture $($report.architecture), WebView2 $($report.webView2Version)"
    Invoke-Check 'Node.js version' $node @('--version')
    Initialize-WindowsBuildTools
    Initialize-Rust "stable-$target" $minimumRust
    $cargo = (Get-Command cargo.exe -CommandType Application).Source

    # Use the same target directory for native checks, Tauri builds, and artifact lookup.
    $env:CARGO_TARGET_DIR = Join-Path $desktop 'src-tauri\target'
    $outputDirectory = Join-Path $env:CARGO_TARGET_DIR "$target\$buildProfile"
    $application = Join-Path $outputDirectory "$($config.mainBinaryName).exe"
    $runningBuild = Get-Process -Name $config.mainBinaryName -ErrorAction SilentlyContinue |
        Where-Object Path -eq $application
    if ($runningBuild) { throw "Close the running $($config.productName) verification build so Windows can replace its executable." }

    $unitTests = @(Get-ChildItem -LiteralPath 'tests\unit' -File -Recurse |
        Where-Object Name -match '\.test\.(?:mjs|ts)$' |
        Sort-Object FullName | ForEach-Object FullName)
    if ($unitTests.Count -eq 0) { throw 'No Node unit tests were found.' }
    $report.stage = 'node_tests'
    Invoke-Check 'Node unit tests' $node (@('--max-old-space-size=64', '--test') + $unitTests)

    Push-Location -LiteralPath $desktop
    try {
        $report.stage = 'desktop_dependencies'
        Invoke-Check 'Locked npm dependency install' $npm @('ci', '--prefer-offline', '--no-audit', '--no-fund')
        $report.stage = 'rust_format'
        Invoke-Check 'Rust formatting' $cargo @('fmt', '--manifest-path', $manifest, '--', '--check')
        $report.stage = 'rust_tests'
        Invoke-Check 'Rust tests' $cargo @('test', '--locked', '--manifest-path', $manifest, '--target', $target)
        $report.stage = 'rust_lint'
        Invoke-Check 'Rust lint' $cargo @('clippy', '--locked', '--manifest-path', $manifest, '--target', $target, '--all-targets', '--', '-D', 'warnings')
        $report.stage = 'desktop_build'
        $buildArguments = @('run', 'build', '--', '--ci', '--no-sign', '--target', $target)
        if (-not $FinalProduct) { $buildArguments += '--debug' }
        if ($BuildInstaller) { $buildArguments += @('--bundles', 'nsis') } else { $buildArguments += '--no-bundle' }
        Invoke-Check 'Tauri build and frontend type check' $npm ($buildArguments + @('--', '--locked'))
    } finally {
        Pop-Location
    }

    if (-not (Test-Path -LiteralPath $application -PathType Leaf)) {
        throw "The Tauri build did not produce the expected app at $application."
    }
    Write-Host "Built desktop application at $application"
    if ($BuildInstaller) {
        $installer = Join-Path $outputDirectory "bundle\nsis\$($config.productName)_$($config.version)_x64-setup.exe"
        if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) { throw "NSIS installer missing at $installer." }
        Write-Host "Built unsigned installer at $installer"
        $hash = Get-FileHash -LiteralPath $installer -Algorithm SHA256
        $report.installer = [ordered]@{
            name = Split-Path -Leaf $installer
            path = Resolve-Path -LiteralPath $installer -Relative
            sha256 = $hash.Hash
        }
        $hash | Format-List | Out-Host
    }

    if ($FinalProduct) {
        Write-Host "For the final installed Windows app checklist, see $($report.installedAppAcceptanceGuide)."
        Write-Host "For hosted Phase 3 and 4 acceptance, see $($report.hostedAcceptanceGuide)."
    }

    if ($IncludePlaybackProbe) {
        $report.stage = 'playback_probe'
        $report.playback = 'started'
        $probe = Join-Path $PSScriptRoot 'setup-windows.ps1'
        if ($NoLaunch) {
            & $probe -SkipPlayback
            $report.playback = 'built_only'
        } else {
            $probeLog = Join-Path $logDirectory 'playback-probe.log'
            & $probe | Tee-Object -FilePath $probeLog
            foreach ($marker in @('WEBVIEW2_STARTED', 'SEEK_AND_PLAY_CONFIRMED', 'SEGMENT_PASS')) {
                if (-not (Select-String -LiteralPath $probeLog -Pattern "^$marker(?:\s|$)" -Quiet)) {
                    throw "Playback probe did not report $marker. See $probeLog."
                }
            }
            Write-Host 'PASS native WebView2 playback probe.'
            $report.playback = 'passed'
        }
    }

    if (-not $NoLaunch) {
        $report.stage = 'desktop_launch'
        $report.appLaunch = 'started'
        $appProcess = Start-Process -FilePath $application -PassThru
        if ($appProcess.WaitForExit(5000)) {
            throw "The desktop app exited during startup (exit code $($appProcess.ExitCode))."
        }
        $report.appLaunch = 'passed'
        Write-Host "The desktop app is running. For interactive checks, see $($report.installedAppAcceptanceGuide)."
    }
    $report.stage = 'complete'
    $report.result = 'PASS'
    Write-Host 'PASS automated Windows build and verification.'
} catch {
    Write-Host "FAIL $($_.Exception.Message)"
    throw
} finally {
    Pop-Location
    try {
        $report | ConvertTo-Json | Set-Content -LiteralPath $summaryFile -Encoding UTF8
        Write-Host "Verification summary saved at $summaryFile"
        Write-Host "Verification log saved at $logFile"
    } finally {
        Stop-Transcript | Out-Null
    }
}
