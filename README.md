# CourseDetective

> Videos are large and learning is a journey

CourseDetective is a macOS and Windows learning app with offline study tools and optional Free cloud features. Current release verification is recorded in [docs/DECISIONS.md](docs/DECISIONS.md).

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

On macOS, the Apple silicon and universal releases open the same local library for your macOS account. To test an empty first launch, open the ZIP in a separate macOS user account. [First-launch and upgrade checks](docs/installed-app-acceptance.md#check-first-launch-and-upgrade-on-macos)

When creating a course, choose **Enter times** for manual chapters or **Plan from captions** to create bounded chapters from an authorized SRT or WebVTT file. Planning runs on the device and saves the chapters with their source captions. The **Cloud lesson draft** panel lets you queue and generate a draft for each chapter after signing in and granting consent. Open the timestamp on a saved draft to read the cited caption, or replay the cited span while connected to YouTube. [Cloud workflow and verification](supabase/README.md)

For an existing long chapter, choose **Generate chapter draft and quiz** in the cloud study panel. The app divides the AI work into smaller segments and keeps the chapter, notes and completion status. The chapter draft and quiz open offline once generated. If processing stops at a Free quota limit, use **Resume chapter generation** after the displayed retry time. [Segmented generation and Free limits](supabase/README.md#long-chapters-within-an-existing-course)

The **Course outline** groups adjacent saved drafts with matching topic titles. It keeps chapters in playback order and shows any intervals between them. Expand **Lesson summary** to see the saved summary and section headings offline. The outline updates as you save each draft.

Paste a YouTube link and choose **Split by duration** to preview 3, 4, 5, 6, 7, or 9 chapters. Enter the video's duration if the app cannot look it up. Enter a course title and creator, then edit chapter names or boundaries before saving. Each interior boundary is shared by two chapters, so they cover the entire video without gaps. If you later obtain authorized SRT or WebVTT captions, open the course and choose **Transcript → Import captions**. Existing chapter bounds, notes and progress are kept. For shorter chapters sized around caption evidence, use **Plan from captions** when creating a course.

Open **Study schedule** in the course outline. Set study days, daily minutes, estimated playback speed and reading and revision time. The schedule works offline and updates from unfinished chapters and the current local date.

**Study activity** tracks active time in the visible course workspace. The timer pauses when the app loses focus or after a minute without interaction. Playback in the separate player is outside this timer.

The **Placement test** uses a chapter's saved quiz questions. A perfect score marks the chapter as mastered and preserves its completion status. **Roadmaps** group courses in study order and can require earlier courses before opening later ones.

### Optional cloud sync

Sign in and expand **Cloud sync**. Confirm consent to upload the local library's notes and chapter completion, then enable sync. Select **Sync now** after reconnecting or after editing on another device. **Pause sync on this device** stops transfers. To delete the remote copy, use the account deletion workflow.

On a second device, choose **Library → Import sync layout** with the file from **Export course → Sync layout** on the first device. Sign in to the same account and sync. The layout carries the course and chapter IDs, titles, creator, video URL and timestamps. Notes and completion arrive through sync. Chapters, captions, drafts, quizzes and flashcards retain their local workflows. After cloud account expiry, sign in with a new account and explicitly enable sync to restore notes and completion from your local library.

Open **Lesson notes** in any chapter to add private, autosaving Markdown notes. Enter an optional **Bookmark time** within the chapter and press Enter or leave the field to save it. **Replay bookmark** starts playback there when YouTube is reachable. Notes are stored in the app's local library and are available offline.

Open **Flashcards** in a chapter to create, review or edit your own cards offline. Reveal the answer, then choose **Again** for another review in 10 minutes or **Remembered** to move through 1-, 3-, 7-, 14-, 30- and 60-day intervals. Editing the question or answer makes the card due again. Review times are saved on the device.

With the updated Edge Function, new supported drafts can include three to five evidence-linked questions. Open **Lesson quiz**, select one answer per question, and choose **Check answers**. Scores, explanations and caption references are available offline. **Study activity** in the course outline shows saved quiz and flashcard activity.

With the updated backend, open **Cloud lesson draft → Lesson tutor** to ask about a captioned chapter. Confirm consent for each question. The app looks up relevant captions locally and uses the Free Gemini quota to answer with timestamped references. The tutor is available online, and its answers clear when you leave the chapter. [Tutor verification](supabase/README.md#verify-the-lesson-tutor)

Choose **Export course** in the workspace to save Markdown or JSON locally. Markdown includes Obsidian chapter links. Choose a new filename for each export.

For a captioned course with multiple chapters, sign in under **Cloud lesson draft** and open **Generate course drafts**. Confirm permission to share its remaining captions, then start the run. The app saves one chapter at a time and pauses on quota limits or errors. Use **Pause after this chapter** to stop after the current request. Reopen the course, sign in to the same project and account, and choose **Resume course generation** to continue from the saved checkpoint.

With the updated backend, new course draft jobs can use brief context from contiguous neighboring chapters. Draft citations still point to captions inside their own chapter. [Two-chapter live check](supabase/README.md#verify-course-generation-with-neighboring-context)

## One-command Windows verification

For final acceptance, open PowerShell in the latest project checkout on Windows x64. Set the two public build values in the packaging environment, then run the full verifier and build the unsigned release installer. Learners use their email and password for the app's managed cloud account. [Release setup](docs/managed-cloud-release.md)

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\verify-windows.ps1 -FinalProduct -NoLaunch
```

The first run can take several minutes. The verifier reuses installed tools and uses WinGet for missing Node.js, WebView2, Rustup and Visual Studio C++ build tools. It downloads the Rust compiler in the verification terminal after installing Rustup, so its status appears in the verification log. It loads the C++ and Rust environments, restores locked dependencies, discovers the Node unit tests, runs the Rust tests and lint checks, type-checks the frontend, and builds the Tauri app. The release build uses only the public Supabase project reference and publishable key. A separate hosted acceptance pass exercises real cloud features.

- `-FinalProduct` builds the unsigned release NSIS installer. `summary.json` records its repo-relative path and SHA-256, plus the app, Windows and WebView2 versions. Open the installer at that path to test the installed product.
- Omit `-FinalProduct` for a debug build. Use `-BuildInstaller` if you need a debug installer.
- Omit `-NoLaunch` to smoke-test startup of the built executable before installing.
- Add `-IncludePlaybackProbe` to also build and run the Phase 0 WebView2 probe. Click **Play test segment** and close the probe after `SEGMENT_PASS`. With `-NoLaunch`, this option only builds the probe.
- Each run writes `summary.json` and `verification.log` under `.tmp/windows-verification/`. Send the summary after a pass or the full log if a stage fails. Close any earlier verification build before rerunning. If a Microsoft installer requests a restart, restart Windows and run the same command again.

After installing the final package, run the shared checklist for keyboard navigation, automatic and offline duration entry, playback, exports, cloud study tools, and performance. Record installed-app results alongside the verifier summary. The same checklist covers the packaged macOS run. [Final installed-app acceptance](docs/installed-app-acceptance.md)

To spot-check a quiz offline, grade a fresh quiz-capable draft, then disconnect and reopen the chapter. Confirm the score and caption references still appear. Choose **Export course → Markdown** while offline and open the file to check its chapters and saved study material.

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
