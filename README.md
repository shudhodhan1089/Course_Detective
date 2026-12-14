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

When creating a course, choose **Enter times** for manual chapters or **Plan from captions** to create bounded chapters from an authorized SRT or WebVTT file. Planning runs on the device and saves the chapters with their source captions. The **Cloud lesson draft** panel lets you queue and generate a draft for each chapter after signing in and granting consent. Open the timestamp on a saved draft to read the cited caption, or replay the cited span while connected to YouTube. [Cloud workflow and verification](supabase/README.md)

The **Course outline** groups adjacent saved drafts with matching topic titles. It keeps chapters in playback order and shows any intervals between them. Expand **Lesson summary** to see the saved summary and section headings offline. The outline updates as you save each draft.

For a captioned course with multiple chapters, sign in under **Cloud lesson draft** and open **Generate course drafts**. Confirm permission to share its remaining captions, then start the run. The app saves one chapter at a time and pauses on quota limits or errors. Use **Pause after this chapter** to stop after the current request. Reopen the course, sign in to the same project and account, and choose **Resume course generation** to continue from the saved checkpoint.

With the updated backend, new course draft jobs can use brief context from contiguous neighboring chapters. Draft citations still point to captions inside their own chapter. [Two-chapter live check](supabase/README.md#verify-course-generation-with-neighboring-context)

## One-command Windows verification

On a Windows x64 machine, open PowerShell in the latest project checkout and run the verifier.

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\verify-windows.ps1
```

The first run can take several minutes. The verifier reuses installed tools and uses WinGet for missing Node.js, WebView2, Rustup and Visual Studio C++ build tools. It downloads the Rust compiler in the verification terminal after installing Rustup, so its status appears in the verification log. It loads the C++ and Rust environments for this run, restores locked dependencies, runs the Node and Rust tests and Rust lint checks, builds the Tauri desktop app, and launches it. The build type-checks the frontend. This local workflow needs no Supabase or Gemini credentials.

- Add `-NoLaunch` for automated checks and a desktop build without launching the app or probe.
- Add `-BuildInstaller` to build an unsigned NSIS installer and display its SHA-256.
- Add `-IncludePlaybackProbe` to also build and run the Phase 0 WebView2 probe. Click **Play test segment** and close the probe after `SEGMENT_PASS`. With `-NoLaunch`, this option only builds the probe.
- Each run writes a timestamped report under `.tmp/windows-verification/`. Close any earlier verification build before rerunning. If a Microsoft installer requests a restart, restart Windows and run the same command again.

When the desktop app opens, create a course with a YouTube video and an authorized SRT or WebVTT file. Check caption reading, progress after restarting, the lesson's seek and pause behavior, the **Open YouTube** fallback and offline access to saved material. These are interactive checks. [Phase 0 fixture and playback instructions](directives/phase-0.md#playback)

## Phase 0 Windows playback probe

Publish the project to a private GitHub repository and clone it on Windows. If Git is unavailable on Windows, use **Code → Download ZIP** on GitHub and extract it. Open PowerShell in the project folder and run the setup script.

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
