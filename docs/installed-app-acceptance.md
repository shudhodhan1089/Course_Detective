# Final installed-app acceptance

Run this checklist against the release candidate on macOS and during the final Windows x64 verification. Use a test OS profile or a disposable local library and test accounts on the Free project. Keep the user's existing library and credentials out of the run. Use [the managed build setup](managed-cloud-release.md) and the [hosted acceptance guide](macos-phase-3-4-acceptance.md) for accounts, sync and retention.

## Identify the build

- **macOS.** Open the packaged `CourseDetective.app` produced by the managed release build. Record the build path, app version and architecture. Run `file` on `CourseDetective.app/Contents/MacOS/CourseDetective` and verify the bundle with `codesign --verify --deep --strict CourseDetective.app`. Record the signature and notarization status for distribution. A universal bundle needs runtime evidence for each architecture claimed.
- **Windows x64.** Run [the final Windows verifier](../README.md#one-command-windows-verification) with `-FinalProduct -NoLaunch`. Confirm the NSIS installer filename and SHA-256 match `summary.json`, then install and open **CourseDetective** from the Start menu. Record WebView2 and Windows versions, the verifier result and the observed installed-app results.
- Record the OS version, machine architecture, installed RAM and build revision on both platforms. Record the exact Windows security or macOS Gatekeeper warning if one appears. Use the packaging instructions for a trusted test build.

### Check first launch and upgrade on macOS

1. For a fresh install check, sign in to a separate macOS user account, extract the ZIP, open `CourseDetective.app`, and check that the library is empty before signing in to CourseDetective. Create a disposable course, quit and reopen, and confirm the new course persists.
2. For an upgrade check, prepare a disposable library and note one existing course and its progress. Quit the app and open the new build from the same macOS user account. Confirm the course and progress are still there. Both the Apple silicon and universal releases use the same application identifier and store the library separately from the app bundle. Re-extracting a ZIP on the same macOS account reopens that library.

On either platform, first launch should show **Privacy and terms**. Confirm both provider links open in the default browser, then select **Agree and continue**. Confirm the dashboard opens, acceptance survives a restart, and **Privacy and terms** remains accessible in the sidebar. Existing libraries should appear after accepting the new policy.

During final Windows acceptance, repeat the upgrade check in a disposable Windows profile if the previous installer is available. Start with a course saved in the earlier package, install the renamed release, and verify the original course and progress. Record which Start menu shortcuts remain and whether they launch the expected app version.

## Check the local learning flow

1. Confirm the exact app name **CourseDetective** and headline **Videos are large and learning is a journey**. Open the dashboard, library, roadmaps and course workspace. Verify the mountain icon in the Dock or Start menu and switch between Forest dim and Forest light. Quit and reopen to check the chosen theme persists.
2. Use the keyboard to activate **Skip to content**, navigate to **New course**, and move through the form. Verify visible focus, logical Tab and Shift+Tab order and Enter/Space activation. Open a confirmation dialog, press Escape to dismiss, and verify keyboard focus returns to a usable control. Enable the OS reduced-motion setting and check that interface transitions and animations stop.
3. Paste a supported public YouTube URL and select **Split by duration**. For a build with [automatic lookup configured](../supabase/README.md#optional-youtube-duration-lookup), verify the displayed source title and creator and compare the filled duration with YouTube. Choose four chapters and edit an interior boundary. Verify the next chapter starts at that boundary and the last chapter ends at the known duration. With Wi-Fi off, create a separate course using a manually entered duration.
4. Use the authorized caption fixture to verify source attribution, caption import, timestamp reading and original playback. Verify the player seeks to a nonzero chapter start and pauses at the end. Use **Open YouTube** and confirm the browser opens the same video at the chapter time. Use the [playback fixture](../directives/phase-0.md#playback) for platform-specific details.
5. Save a note with a bookmark, review a flashcard, mark a chapter complete and check that the study schedule recalculates. Quit and reopen offline to confirm the course, caption text, note, review and completion persist. Confirm the saved bookmark remains visible while playback is unavailable.
6. Verify offline native save and open dialogs for Markdown, JSON and sync-layout files, including cancellation and reimport of a previously saved layout. Follow the [offline export and sync-layout checklist](macos-phase-3-4-acceptance.md#6-offline-export-and-sync-layout-file-pickers).

## Check the hosted learning flow

1. Use the managed signup workflow with an authorized test inbox, confirm receipt of the email, and sign in. Use the [managed account checklist](managed-cloud-release.md#build-and-accept) to check active-draft recovery. Record the status of public signup separately from administrator-created test accounts.
2. Verify a two-chapter captioned course, its quiz and caption tutor. Open the citations and confirm the timestamps and caption text belong to the cited chapter. Verify quotas with the simulated failure tests and retain any retry time returned by a genuine Free-tier pause. [Hosted generation checks](macos-phase-3-4-acceptance.md#2-phase-3-generation-quizzes-and-tutor)
3. With an approved Free preview account, use the [captionless NASA launch poll](https://www.youtube.com/watch?v=KKuYKc4x5xc) from **0:05–0:55**. Ask the tutor about the launch weather, check the answer and replay its evidence. Analyze the same window and generate a draft and quiz. Check source replay, grade the saved quiz and run placement offline. Reopen offline and compare both scores with the scores saved before quitting. [Link-only draft, quiz and placement steps](macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos)
4. Verify consented notes and completion sync across two separate libraries, conflicting note edits, deletion, account expiry and restore under a new identity. Confirm local study data survives expiry and the restore prompts for consent. [Sync and restore steps](macos-phase-3-4-acceptance.md#3-phase-4-sync-across-two-local-libraries)

## Record performance and outcomes

- On an 8 GB macOS or 4 GB Windows system when available, measure three launches from a fully closed app to a usable dashboard. Record the three times and their median. Measure steady idle memory on the dashboard and steady memory during playback. Include the app and its dedicated WebView processes where attributable. Record the tool, the memory unit and any helper process you could not attribute. Compare the results with the targets of under 3 seconds, 200 MB idle and 500 MB during playback.
- Inspect the package and the disposable app library after playback, study and export. Record any persisted media files or model weights and separate OS-managed WebView caches in the observations.
- Record **Pass**, **Fail** or **Pending** for each applicable check, with the build, expected result and observed result. Keep provider secrets, account credentials and private learning material out of screenshots and logs. Share the Windows verifier summary alongside the installed-app results.
