<p align="center">
  <img src="apps/desktop/src-tauri/icons/icon.png" alt="CourseDetective mountain icon" width="96">
</p>

<h1 align="center">CourseDetective</h1>

<p align="center"><em>Videos are large and learning is a journey</em></p>

Turn a YouTube tutorial into a course. Split it into chapters, watch them at your pace, and keep your notes, bookmarks, and flashcards together. You can use the local study tools without an account.

## Download and install

| Platform | Download and open |
| --- | --- |
| **Windows x64** | [Download the installer (.exe)](https://github.com/shudhodhan1089/Course_Detective/releases/download/v0.1.1/CourseDetective_0.1.1_x64-setup.exe), run it, then open **CourseDetective** from the Start menu. |
| **Mac with Apple silicon** | [Download the ZIP](https://github.com/shudhodhan1089/Course_Detective/releases/download/v0.1.1/CourseDetective-0.1.1-macos-arm64.zip), unzip it, drag **CourseDetective.app** to **Applications**, then open it. |

The current download is the **0.1.1 prerelease**. Windows may show a SmartScreen warning because the installer is unsigned. macOS may show a Gatekeeper warning because the app uses an ad-hoc signature and has no Apple notarization. Download from this repository and compare the file with its SHA-256 checksum on the release page. [Release and checksums](https://github.com/shudhodhan1089/Course_Detective/releases/tag/v0.1.1) · [Windows SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) · [Apple Gatekeeper](https://support.apple.com/en-us/102445)

## Start your first course

1. On the **Dashboard**, paste a YouTube tutorial link and choose **Create course**. Try the [NASA sample clip](https://www.youtube.com/watch?v=KKuYKc4x5xc) for a quick walkthrough.
2. Choose **Split by duration**, pick a chapter count, and adjust the titles or end times. If CourseDetective cannot look up the duration, enter it yourself. Select **Save course**.
3. Pick a chapter from the outline and select **Play lesson**. If embedded playback is unavailable, use **Open YouTube** to start at the chapter timestamp in your browser.
4. Open **Lesson notes** to jot things down or save a timestamp bookmark. Open **Flashcards** to make review cards, then select **Mark complete** when you finish the chapter.

![CourseDetective dashboard with a YouTube link field and the Create course button](docs/images/dashboard.jpg)

<details>
<summary><strong>See chapter splitting and the study workspace</strong></summary>

**Split by duration** offers 3, 4, 5, 6, 7, or 9 chapters. The preview makes it easy to rename chapters and move their shared boundaries before saving.

![Course creation screen showing a 56-second sample video split into three editable chapters](docs/images/chapter-split.jpg)

**Course outline** keeps chapter timestamps and progress visible while you work. This sample chapter has a saved note with a replayable bookmark.

![Study workspace showing playback controls, a three-chapter outline, and an open lesson note with a timestamp bookmark](docs/images/study-workspace.jpg)

</details>

## Study offline and use optional cloud tools

- **On your device.** Reopen your courses, notes, flashcards, and progress offline. YouTube playback needs an internet connection. Use **Export course** to save a Markdown or JSON copy.
- **Captions.** An authorized SRT or WebVTT caption file is optional. Add it when creating the course, or open **Transcript → Import captions** later. Use **Plan from captions** to let the app choose chapter boundaries from the caption file.
- **Cloud study tools.** Sign in to use optional sync for notes and completion. AI drafts, quizzes, and the lesson tutor are a preview for approved accounts. Availability depends on the video and remaining Free quota, especially for long videos.

## Build and verify from source

See the [developer guide](docs/development.md) for prerequisites, local setup, the Windows verifier, and tests. The [project plan](CousreDetective-PLAN.md), [Obsidian notes](knowledge/CousreDetective.md), and [decision log](docs/DECISIONS.md) cover design and verification history.

### One-command Windows verification

The [Windows verification instructions](docs/development.md#one-command-windows-verification) are for source builds. The Windows installer above is ready to run.
