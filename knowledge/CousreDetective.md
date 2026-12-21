---
aliases:
  - CourseDetective
---

# CourseDetective project memory

> Videos are large and learning is a journey

CourseDetective is a macOS and Windows learning application with the Forest Journey theme. Both platforms passed the Phase 1 manual checks for caption import, playback, browser fallback and offline data retention. The first live Phase 2 draft reached **Draft ready**, reopened offline on the Mac and recovered after reconnecting. See [[Free cloud and account retention]] for cloud verification and [[Desktop architecture]] for the current Phase 3 study tools.

- [[Phase 0 evidence and open checks]] records what passed and what would close the current gate.
- [[Desktop architecture]] covers the three-layer design, native runtime, local database and interface.
- [[Source evidence and video playback]] covers authorized transcript import, YouTube embeds and evidence validation.
- [[Free cloud and account retention]] covers provider constraints, inference consent, quotas and deletion.
- [[Project memory workflow]] explains how to maintain this vault before and after engineering work.

## Phase 3

- [x] Reopen **The Land of the Gatekeepers** with the Mac disconnected, then reconnect and confirm **Draft ready**. The operator confirmed both checks on macOS.
- [x] Show readable draft citation timestamps, local caption text and replay controls. The citation bounds and offline display passed fixture checks.
- [x] Start Phase 3 with local automatic chapter planning and resumable per-chapter jobs. Verify a paused first job and its validated draft across restarts with fixtures. See [[Desktop architecture]] for the next pipeline steps.
- [x] Run the combined Windows verifier and check the mountain icon in the packaged app. The verification log confirms the installer build and passing automated tests. The operator confirmed the installed icon.
- [x] Build a local course outline from saved draft summaries. Group adjacent matching topics, show pending chapters and uncovered intervals, and refresh the outline after a draft is saved.
- [x] Add resumable sequencing across chapters with a foreground run, a pause control and saved quota checkpoints. Fixture testing used no live Gemini quota.
- [x] Add bounded neighboring-caption context to new course runs while keeping citations within each chapter. Verify legacy jobs and the SQLite upgrade locally.
- [x] Verify a hosted two-chapter run with neighboring context on the Free test project. Both Sintel drafts completed on their first generation attempt and cited only their own chapter. [Live test steps](../supabase/README.md#verify-course-generation-with-neighboring-context)
- [x] Verify the neighboring-context build on Windows x64. The December 14 log confirms 27 Node tests, 28 Rust tests, and the unsigned NSIS installer build.
- [x] Add offline chapter notes with Markdown autosave and timestamp bookmarks. Local fixtures verify reopen, navigation, replay bounds and deletion. The operator confirmed notes work offline on macOS.
- [x] Add offline chapter flashcards with saved spaced-repetition reviews and editable questions and answers. The operator confirmed flashcards work in the desktop app while online.
- [x] Implement evidence-linked chapter quizzes with offline grading, saved attempts, retakes and timestamp replay. Verified with native and browser fixtures.
- [x] Add course study activity based on completed chapters, graded quiz attempts and flashcard reviews.
- [x] Verify quizzes from the hosted Free project. The two Sintel drafts returned three questions each with chapter-bounded citations. [Hosted quiz steps](../supabase/README.md#verify-a-generated-quiz)
- [x] Implement the evidence-linked tutor with local caption search, explicit consent and Free quota controls. Verified locally.
- [x] Verify the caption-backed tutor on the hosted Free project. It identified the dragon from the second Sintel chapter and cited cues from that chapter.
- [x] Add an offline study scheduler with available weekdays, daily minutes, estimated playback speed, reading and revision time, and unfinished chapter work that rolls forward.
- [x] Add offline placement based on saved quiz questions, course roadmaps with prerequisites, and active study time in the focused workspace.

## Phase 4

- [x] Export one course to local Markdown or JSON, including Obsidian chapter links in Markdown and saved study material in both formats.
- [x] Add cloud account warnings at 25 days, expiry at 30 days, and delete-now with shared cleanup. Verified with disposable SQL and desktop fixtures.
- [x] Implement duration-based chapter splits from a YouTube link, including videos without captions. Offer 3, 4, 5, 6, 7, or 9 contiguous chapters with editable boundaries.
  - The operator confirmed the original splitter worked. Verified locally with an official metadata response fixture and an offline manual duration fallback. Saved ranges play the original video. See [[Source evidence and video playback]].
- [x] Deploy the official YouTube duration lookup function to Supabase Free and configure managed builds to use their packaged project for it. The hosted function rejects invalid video IDs and returns `METADATA_DISABLED` without a key.
- [x] Verify live YouTube duration lookup after the operator saves the restricted key. Supabase Free and the managed native macOS command returned 56 seconds for the NASA clip. The desktop form used that response to split it into four 14-second chapters.
- [x] The operator confirmed that the installed Mac app under the new **CourseDetective** name automatically filled in `0:56` for the NASA clip. [Installed-app checklist](../docs/installed-app-acceptance.md#check-the-local-learning-flow)
- [x] Let learners add authorized captions to an existing link-only course without rebuilding its chapters or losing progress.
- [x] Run one live Gemini Free request with a public YouTube URL as the video input. It returned the two expected spoken answers and declined the unsupported question.
- [x] The operator confirmed that the short NASA clip had no captions and both 0:09 and 0:47 matched playback. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Add link-only Ask Tutor behind the managed Free preview. SQL and API fixtures cover quota pauses and unavailable videos. The hosted Free check passed with a clipped window that started after zero. Local native and UI checks covered consent, offline behavior and replay. Built the managed macOS arm64 debug bundle. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Enroll both of the operator's confirmed test accounts in the Free link-only Tutor preview. Verified both IDs match the hosted allowlist and billing stays unlinked.
- [x] The operator verified the installed macOS link-only Ask Tutor on NASA's launch-poll clip. Both answers and replay times passed.
- [x] The operator reported passing the final Windows installed-app checklist, which included link-only Ask Tutor and evidence replay.
- [x] Implement a local preview for link-only drafts and quizzes. Analyze one video window, save its timestamped evidence separately, then reuse the existing resumable draft queue and offline quiz grader. Local fixtures cover the full path.
- [x] Deploy the link-only draft and quiz preview to the Free test project. The uncaptioned NASA clip produced a real draft with eight timestamped citations and three source-checked quiz questions. The native library reopened the draft and graded the quiz offline. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] The operator passed draft generation, evidence replay and offline quiz on the installed macOS app using the uncaptioned NASA clip. [macOS checklist](../docs/macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos)
- [x] Generate drafts and quizzes in bounded segments inside an existing long or dense chapter. Verified the supplied Karpathy captions on the original 48:37 chapter, a ten-hour link-only plan, quota recovery, offline grading, and hosted Free acknowledgement after saving a live NASA draft. See [[Source evidence and video playback#Resumable generation inside an existing chapter]].
- [ ] Verify a long link-only source end to end with Free Gemini. The Karpathy link returned repeated HTTP 503 responses before citation validation. The ten-hour result is a local planning and cloud-storage test. See [[Source evidence and video playback#Long-video check with Karpathy’s micrograd tutorial]].
- [x] Enable offline placement for link-only courses with saved quiz questions. Native and desktop interface tests cover availability after draft generation, retakes, persistent mastery and independent lesson progress. Placement uses no Gemini quota.
- [x] The operator verified link-only placement in the installed macOS app using the saved NASA quiz. The score persisted after reopening offline.
- [x] Verify the export and sync-layout file round trip offline with real files and two disposable SQLite libraries. The desktop UI fixture covered all three export actions and import with cancellation.
- [x] The operator passed the installed macOS Markdown, JSON and sync-layout file dialogs, including offline layout import. [Native picker checklist](../docs/macos-phase-3-4-acceptance.md#6-offline-export-and-sync-layout-file-pickers)
- [x] The operator reported passing the final Windows installed-app checklist, which included offline export and sync-layout import.
- [x] Verify scheduled Supabase Free cleanup with a disposable identity. The 25-day warning and 30-day access cutoff passed. Cron deleted the Auth identity, queued draft and private sync data. The permanent hourly job succeeded on its first run. See [[Free cloud and account retention#Hosted scheduled cleanup]].
- [x] Implement opt-in notes and completion sync, conflict copies, durable retries, cross-device sync layouts and consent to restore from local data under a new account.
- [x] Verify hosted sync across two isolated native desktop libraries and restore under a new disposable account after expiry. Notes, conflict copies, deletion handling and completion passed. Explicit restore consent was required. See [[Free cloud and account retention#Hosted sync and restore]].

Defer intermediate interactive Windows runs until final acceptance. Keep [one verifier](../verify-windows.ps1) for prerequisites, tests and the release installer. New Node and Rust tests are picked up automatically. Use `-FinalProduct -NoLaunch` for the release installer, then run the installed-app checklist. Share `summary.json` after a pass or the full log on a failure.

Use the [macOS hosted acceptance checklist](../docs/macos-phase-3-4-acceptance.md) for the Free backend, two-library sync, expiry and explicit restore. The Windows verifier includes the checklist path in its report.

## Phase 5 and managed release

The current macOS release scope is Apple silicon. Intel and universal release acceptance are deferred at the operator's request. Earlier build and test results remain recorded below.

- [x] Ship the learner account UI with managed sign-in and email-confirmation signup. The build maintainer supplies the app's public project configuration.
- [x] Add active-draft recovery, chapter navigation and confirmed cancellation for generation conflicts.
- [x] Deploy the hosted recovery migration and updated Edge Function to the Free development project. Verified the signed-in active-job endpoint with a disposable account.
- [x] Run the 10-minute, two-hour, ten-hour and 100-hour transcript tests. Verify keyboard navigation, visible focus, reduced motion and both Forest themes in desktop UI fixtures.
- [x] Build and signature-check the managed Apple silicon macOS release candidate. Rechecked the extracted arm64 `0.1.0` bundle, archive SHA-256 and absence of bundled library, media and model files. This is an ad-hoc-signed test package. [Apple silicon ZIP](../.tmp/phase5/release/CourseDetective-0.1.0-macos-arm64.zip)
- [x] Build the universal macOS `0.1.0` preview for Apple silicon and Intel. Verified both executable architectures, the ad-hoc signature after extraction, and the ZIP checksum. All 64 Intel-targeted Rust tests passed under Rosetta. [Local preview ZIP](../.tmp/phase5/release/CourseDetective-0.1.0-macos-universal.zip)
- [x] The operator verified playback, timestamped browser fallback and offline reopening in the installed macOS universal `0.1.0` preview. All three reported dashboard launches were under 1 second against a target of under 3 seconds. Reported peak playback memory was about 337 MB against a target of under 500 MB.
- [x] Idle dashboard memory passed on the Apple silicon build. The operator's Activity Monitor screenshot shows 35.0 MB for CourseDetective, 13.8 MB for Graphics and Media, 5.5 MB for Networking and 54.6 MB for tauri://localhost. The visible app total was 108.9 MB against a 200 MB target. [Final acceptance checklist](../docs/installed-app-acceptance.md#record-performance-and-outcomes)
- [x] The operator configured SMTP and confirmed the signup flow worked in the installed macOS app. [Free SMTP setup](../docs/managed-cloud-release.md#verify-public-signup-email)
- [x] The operator observed that switching between the Apple silicon and universal bundles on the same macOS account retained the existing courses. Both bundles use one app identifier and keep the library outside the ZIP. [First launch and upgrade checks](../docs/installed-app-acceptance.md#check-first-launch-and-upgrade-on-macos)
- [x] The operator verified that the packaged Apple silicon build opened to an empty library on a fresh macOS user account. The native regression also verified fresh libraries and retention of existing courses.
- [x] Simulate the final Windows verifier with the renamed installer. Verified summary paths, installer SHA-256, app version, Windows version and WebView2 version. [One-command verifier](../README.md#one-command-windows-verification)
- [x] The final Windows x64 verifier passed for CourseDetective `0.1.0` on Windows `10.0.26300.0` with WebView2 `159.0.4402.72`. The transcript confirms 65 Node tests, 65 Rust tests, lint, frontend type checking and the NSIS release build. The installer name and SHA-256 match the summary.
- [x] The operator installed the Windows release and reported passing the installed-app checks. The NASA clip automatically filled in `0:56`. Reported Windows performance met all three targets: startup under 1 second, peak idle memory 97 MB and lesson playback memory about 205 MB. [Final acceptance checklist](../docs/installed-app-acceptance.md)

### Version 0.1.1 distribution preparation

- [x] Require the managed Supabase project and publishable key for all optimized builds. The `0.1.1` Apple silicon bundle contains the expected public configuration. Users create and confirm their own email account through the app.
- [x] Deploy the all-AI approval gate on Supabase Free. The existing tester list remains active. A disposable account verified sign-in rejection before email confirmation, sign-in after confirmation, and denial of five AI routes before quota use. [Approval by email](../docs/managed-cloud-release.md#approve-a-learner-for-free-cloud-ai)
- [x] Add a first-launch privacy and terms screen and bundled font notices. The operator confirmed redistribution rights for the wallpaper and icon. The frontend fixture verified initial consent, persistence, reopening the policy and re-acceptance when the policy version changes.
- [x] Deploy YouTube embed eligibility checks. The native player requires a positive eligibility response and otherwise offers browser playback. The Free backend still reports `0:56` for NASA and confirms embedding is permitted.
- [x] Build and verify the refreshed Apple silicon preview ZIP, checksum and local signature. All 67 Node and 65 macOS Rust tests, Clippy, formatting, frontend and Edge Function type checks passed. [Apple silicon 0.1.1 ZIP](../.tmp/phase5/release/CourseDetective-0.1.1-macos-arm64.zip)
- [x] The Windows x64 `0.1.1` verification attachments report PASS with 67 Node and 65 Rust tests. The operator reported passing installed-app tests on macOS and Windows. [Download handoff](../docs/managed-cloud-release.md#prepare-the-download-page)
- [x] Implement automatic Free cloud AI approval for confirmed addresses on the maintainer's roster. The backend tests cover unconfirmed addresses, changed addresses and removal from the roster. [Email approval procedure](../docs/managed-cloud-release.md#approve-a-learner-for-free-cloud-ai)
- [x] Deploy the email roster support as generation version 29 on Supabase Free with JWT verification. A disposable account confirmed that unconfirmed sign-in and unrostered AI access are denied, adding its confirmed email unlocks AI, and removing the email revokes the same session's AI access. The temporary roster and account were removed. [Approval setup](../docs/managed-cloud-release.md#approve-a-learner-for-free-cloud-ai)
- [ ] Resolve trusted signing, notarization and desktop update delivery before unrestricted public distribution. The current downloads are controlled preview candidates under the zero-cost constraint.

## CourseDetective rename

- [x] Rename the project and app to **CourseDetective** in the master plan, app interface, packaging and release documentation. The rebuilt macOS bundle uses the existing application identifier and managed project. Native library regression tests and hosted sign-in with a disposable user passed. The operator verified live duration lookup in the renamed app.

The [master specification](../CousreDetective-PLAN.md) defines the product requirements. The [directives](../directives/architecture.md) govern operations, and the [decision log](../docs/DECISIONS.md) preserves verification history.
