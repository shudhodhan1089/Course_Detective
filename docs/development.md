# Build and verify CourseDetective

For the published Mac and Windows installers, see the [download guide](../README.md#download-and-install).

## Run the desktop app

Use Node.js 24+ and a stable Rust toolchain. On macOS, install the Xcode command-line tools. On Windows, install the Microsoft C++ Build Tools with the **Desktop development with C++** workload and the WebView2 Runtime. [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/)

```sh
cd apps/desktop
npm ci
npm run dev
```

## One-command Windows verification

For final acceptance, open PowerShell in the latest project checkout on Windows x64. Set the two public build values in the packaging environment, then run the full verifier and build the unsigned release installer. Learners use their email and password for the app's managed cloud account. [Release setup](managed-cloud-release.md)

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\verify-windows.ps1 -FinalProduct -NoLaunch
```

The first run can take several minutes. The verifier reuses installed tools and uses WinGet for missing Node.js, WebView2, Rustup and Visual Studio C++ build tools. It downloads the Rust compiler in the verification terminal after installing Rustup, so its status appears in the verification log. It loads the C++ and Rust environments, restores locked dependencies, discovers the Node unit tests, runs the Rust tests and lint checks, type-checks the frontend, and builds the Tauri app. The release build uses only the public Supabase project reference and publishable key. A separate hosted acceptance pass exercises real cloud features.

- `-FinalProduct` builds the unsigned release NSIS installer. `summary.json` records its repo-relative path and SHA-256, plus the app, Windows and WebView2 versions. Open the installer at that path to test the installed product.
- Omit `-FinalProduct` for a debug build. Use `-BuildInstaller` if you need a debug installer.
- Omit `-NoLaunch` to smoke-test startup of the built executable before installing.
- Add `-IncludePlaybackProbe` to also build and run the Phase 0 WebView2 probe. Click **Play test segment** and close the probe after `SEGMENT_PASS`. With `-NoLaunch`, this option only builds the probe.
- Each run writes `summary.json` and `verification.log` under `.tmp/windows-verification/`. Send the summary after a pass or the full log if a stage fails. Close any earlier verification build before rerunning. If a Microsoft installer requests a restart, restart Windows and run the same command again.

After installing the final package, run the shared checklist for keyboard navigation, automatic and offline duration entry, playback, exports, cloud study tools, and performance. Record installed-app results alongside the verifier summary. The same checklist covers the packaged macOS run. [Final installed-app acceptance](installed-app-acceptance.md)

To spot-check a quiz offline, grade a fresh quiz-capable draft, then disconnect and reopen the chapter. Confirm the score and caption references still appear. Choose **Export course → Markdown** while offline and open the file to check its chapters and saved study material.

## Phase 0 Windows playback probe

Clone the repository on Windows. If Git is unavailable, use **Code → Download ZIP** on GitHub and extract it. Open PowerShell in the project folder and run the setup script.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\setup-windows.ps1
```

The script uses WinGet to install missing Node.js, .NET 10 SDK and WebView2 Runtime tools. It then runs the transcript tests and builds and opens the player. Click **Play test segment** and wait for `SEGMENT_PASS` in the console. Add `-SkipPlayback` to run the transcript tests and compile the probe without opening the player.

If Windows marks scripts from a downloaded ZIP as remote, review the trusted archive and use **Properties → Unblock** on the ZIP before extracting it. If WinGet is missing, install or update [Microsoft App Installer](https://learn.microsoft.com/en-us/windows/package-manager/winget/#install-winget) and reopen PowerShell.

## Transcript tests

Run the source import suite with Node 24 or newer.

```sh
node --max-old-space-size=64 --test tests/unit/transcript.test.mjs
```

## Optional cloud sync

Sign in and expand **Cloud sync**. Confirm consent to upload the local library's notes and chapter completion, then enable sync. Select **Sync now** after reconnecting or after editing on another device. **Pause sync on this device** stops transfers. To delete the remote copy, use the account deletion workflow.

On a second device, choose **Library → Import sync layout** with the file from **Export course → Sync layout** on the first device. Sign in to the same account and sync. The layout carries the course and chapter IDs, titles, creator, video URL and timestamps. Notes and completion arrive through sync. Chapters, captions, drafts, quizzes and flashcards retain their local workflows. After cloud account expiry, sign in with a new account and explicitly enable sync to restore notes and completion from your local library.

## Project references

- [Master specification](../CousreDetective-PLAN.md)
- [Phase 0 runbook](../directives/phase-0.md)
- [Managed cloud and release setup](managed-cloud-release.md)
- [Cloud workflows, migrations, and integration checks](../supabase/README.md)
- [Obsidian project memory](../knowledge/CousreDetective.md)
- [Technical decisions and verification](DECISIONS.md)

Open this checkout as an Obsidian vault to browse the linked project notes.
