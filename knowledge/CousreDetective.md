# CousreDetective project memory

> Videos are large and learning is a journey

CousreDetective is a macOS and Windows learning application with the Forest Journey theme. Both platforms passed the Phase 1 manual checks for caption import, playback, browser fallback and offline data retention. The first live Phase 2 draft reached **Draft ready**, reopened offline on the Mac and recovered after reconnecting. See [[Free cloud and account retention]] for cloud verification and [[Desktop architecture]] for the current Phase 3 study tools.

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
- [ ] Confirm the automatic duration field in the installed macOS app. [Installed-app checklist](../docs/installed-app-acceptance.md#check-the-local-learning-flow)
- [x] Let learners add authorized captions to an existing link-only course without rebuilding its chapters or losing progress.
- [x] Run one live Gemini Free request with a public YouTube URL as the video input. It returned the two expected spoken answers and declined the unsupported question.
- [x] The operator confirmed that the short NASA clip had no captions and both 0:09 and 0:47 matched playback. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Add link-only Ask Tutor behind the managed Free preview. SQL and API fixtures cover quota pauses and unavailable videos. The hosted Free check passed with a clipped window that started after zero. Local native and UI checks covered consent, offline behavior and replay. Built the managed macOS arm64 debug bundle. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Enroll both of the operator's confirmed test accounts in the Free link-only Tutor preview. Verified both IDs match the hosted allowlist and billing stays unlinked.
- [x] The operator verified the installed macOS link-only Ask Tutor on NASA's launch-poll clip. Both answers and replay times passed.
- [ ] Verify link-only Ask Tutor in the final Windows installer.
- [x] Implement a local preview for link-only drafts and quizzes. Analyze one video window, save its timestamped evidence separately, then reuse the existing resumable draft queue and offline quiz grader. Local fixtures cover the full path.
- [x] Deploy the link-only draft and quiz preview to the Free test project. The uncaptioned NASA clip produced a real draft with eight timestamped citations and three source-checked quiz questions. The native library reopened the draft and graded the quiz offline. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] The operator passed draft generation, evidence replay and offline quiz on the installed macOS app using the uncaptioned NASA clip. [macOS checklist](../docs/macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos)
- [x] Enable offline placement for link-only courses with saved quiz questions. Native and desktop interface tests cover availability after draft generation, retakes, persistent mastery and independent lesson progress. Placement uses no Gemini quota.
- [x] The operator verified link-only placement in the installed macOS app using the saved NASA quiz. The score persisted after reopening offline.
- [x] Verify the export and sync-layout file round trip offline with real files and two disposable SQLite libraries. The desktop UI fixture covered all three export actions and import with cancellation.
- [x] The operator passed the installed macOS Markdown, JSON and sync-layout file dialogs, including offline layout import. [Native picker checklist](../docs/macos-phase-3-4-acceptance.md#6-offline-export-and-sync-layout-file-pickers)
- [ ] Verify the file dialogs in the final Windows installer.
- [x] Verify scheduled Supabase Free cleanup with a disposable identity. The 25-day warning and 30-day access cutoff passed. Cron deleted the Auth identity, queued draft and private sync data. The permanent hourly job succeeded on its first run. See [[Free cloud and account retention#Hosted scheduled cleanup]].
- [x] Implement opt-in notes and completion sync, conflict copies, durable retries, cross-device sync layouts and consent to restore from local data under a new account.
- [x] Verify hosted sync across two isolated native desktop libraries and restore under a new disposable account after expiry. Notes, conflict copies, deletion handling and completion passed. Explicit restore consent was required. See [[Free cloud and account retention#Hosted sync and restore]].

Defer intermediate interactive Windows runs until final acceptance. Keep [one verifier](../verify-windows.ps1) for prerequisites, tests and the release installer. New Node and Rust tests are picked up automatically. Use `-FinalProduct -NoLaunch` for the release installer, then run the installed-app checklist. Share `summary.json` after a pass or the full log on a failure.

Use the [macOS hosted acceptance checklist](../docs/macos-phase-3-4-acceptance.md) for the Free backend, two-library sync, expiry and explicit restore. The Windows verifier includes the checklist path in its report.

## Phase 5 and managed release

- [x] Ship the learner account UI with managed sign-in and email-confirmation signup. The build maintainer supplies the app's public project configuration.
- [x] Add active-draft recovery, chapter navigation and confirmed cancellation for generation conflicts.
- [x] Deploy the hosted recovery migration and updated Edge Function to the Free development project. Verified the signed-in active-job endpoint with a disposable account.
- [x] Run the 10-minute, two-hour, ten-hour and 100-hour transcript tests. Verify keyboard navigation, visible focus, reduced motion and both Forest themes in desktop UI fixtures.
- [x] Build and signature-check the managed Apple silicon macOS release candidate. Verify the archive and record its SHA-256. This is an ad-hoc-signed test package.
- [ ] Complete Intel macOS packaging and record runtime verification on a supported host. The Rust target download timed out during this release pass.
- [ ] Measure native dashboard startup and idle and playback memory with the installed app. [Final acceptance checklist](../docs/installed-app-acceptance.md#record-performance-and-outcomes)
- [ ] Configure a Free Auth SMTP sender and verify confirmation delivery to an authorized external inbox. [Managed release](../docs/managed-cloud-release.md)
- [ ] Run the final Windows x64 verifier and test the installed release candidate. [Final acceptance checklist](../docs/installed-app-acceptance.md)

## Tomorrow's target

- [ ] Rename the project and app to **CourseDetective**. Update the name in the master plan, app interface, packaging and release documentation. Verify that existing learners can still open their local libraries and sign in after the rename.

The [master specification](../CousreDetective-PLAN.md) defines the product requirements. The [directives](../directives/architecture.md) govern operations, and the [decision log](../docs/DECISIONS.md) preserves verification history.
