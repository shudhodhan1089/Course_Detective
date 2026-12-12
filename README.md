# CousreDetective

> Videos are large and learning is a journey

CousreDetective is an in-development macOS and Windows learning app. This checkout contains the Phase 1 local desktop library and the Phase 0 feasibility probes. Current verification results are in [docs/DECISIONS.md](docs/DECISIONS.md).

- [Master specification](CousreDetective-PLAN.md)
- [Agent assignments and phase gates](PLAN.md)
- [Phase 0 runbook](directives/phase-0.md)
- [Obsidian project memory](knowledge/CousreDetective.md)

Open this checkout as a vault in Obsidian. Open the local graph from the project memory note to see the linked architecture, source, cloud and verification notes.

## Run the desktop app

Use Node.js 24+ and a stable Rust toolchain. On macOS, install the Xcode command-line tools. On Windows, install the Microsoft C++ Build Tools with the **Desktop development with C++** workload and the WebView2 Runtime. [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/)

```sh
cd apps/desktop
npm ci
npm run dev
```

Create a local course with a YouTube video URL, creator attribution and one or more timestamped chapter ranges. You can attach an authorized SRT or WebVTT file from your computer. Course data, caption evidence and progress are stored locally in SQLite.

## Windows setup and playback test

Publish the project to a private GitHub repository and clone it on Windows. If Git is unavailable on Windows, use **Code → Download ZIP** on GitHub and extract it. Open PowerShell in the project folder and run the setup script.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\setup-windows.ps1
```

The script uses WinGet to install missing Node.js, .NET 10 SDK and WebView2 Runtime tools. It then runs the transcript tests and builds and opens the player. Click **Play test segment** and wait for `SEGMENT_PASS` in the console. Add `-SkipPlayback` to run the transcript tests and compile the probe without opening the player.

If Windows blocks the script from a downloaded ZIP, review the script, then run `Unblock-File -LiteralPath .\setup-windows.ps1` and try again. If WinGet is missing, install or update [Microsoft App Installer](https://learn.microsoft.com/en-us/windows/package-manager/winget/#install-winget) and reopen PowerShell.

## Transcript tests

Run the source import suite with Node 24 or newer.

```sh
node --max-old-space-size=64 --test tests/unit/transcript.test.mjs
```
