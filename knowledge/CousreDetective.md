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
- [ ] Deploy the updated Edge Function to the Free test project and verify a two-chapter live run. [Live test steps](../supabase/README.md#verify-course-generation-with-neighboring-context)
- [x] Verify the neighboring-context build on Windows x64. The December 14 log confirms 27 Node tests, 28 Rust tests, and the unsigned NSIS installer build.
- [x] Add offline chapter notes with Markdown autosave and timestamp bookmarks. Local fixtures verify reopen, navigation, replay bounds and deletion. The operator confirmed notes work offline on macOS.
- [x] Add offline chapter flashcards with saved spaced-repetition reviews and editable questions and answers. The operator confirmed flashcards work in the desktop app while online.
- [x] Implement evidence-linked chapter quizzes with offline grading, saved attempts, retakes and timestamp replay. Verified with native and browser fixtures.
- [x] Add course study activity based on completed chapters, graded quiz attempts and flashcard reviews.
- [ ] Verify one quiz from the hosted Free project. [Hosted quiz steps](../supabase/README.md#verify-a-generated-quiz)
- [x] Implement the evidence-linked tutor with local caption search, explicit consent and Free quota controls. Verified locally.
- [ ] Verify the tutor on the hosted Free project to finish live Phase 3 acceptance.
- [x] Add an offline study scheduler with available weekdays, daily minutes, estimated playback speed, reading and revision time, and unfinished chapter work that rolls forward.
- [x] Add offline placement based on saved quiz questions, course roadmaps with prerequisites, and active study time in the focused workspace.

## Phase 4

- [x] Export one course to local Markdown or JSON, including Obsidian chapter links in Markdown and saved study material in both formats.
- [x] Add cloud account warnings at 25 days, expiry at 30 days, and delete-now with shared cleanup. Verified with disposable SQL and desktop fixtures.
- [x] Implement duration-based chapter splits from a YouTube link, including videos without captions. Offer 3, 4, 5, 6, 7, or 9 contiguous chapters with editable boundaries.
  - The operator confirmed the original splitter worked. Verified locally with an official metadata response fixture and an offline manual duration fallback. Saved ranges play the original video. See [[Source evidence and video playback]].
- [ ] Configure and verify the hosted Free YouTube duration lookup from a packaged app. [Backend setup](../supabase/README.md#optional-youtube-duration-lookup)
- [x] Let learners add authorized captions to an existing link-only course without rebuilding its chapters or losing progress.
- [x] Run one live Gemini Free request with a public YouTube URL as the video input. It returned the two expected spoken answers and declined the unsupported question.
- [x] The operator confirmed that the short NASA clip had no captions and both 0:09 and 0:47 matched playback. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Add link-only Ask Tutor behind the managed Free preview. SQL and API fixtures cover quota pauses and unavailable videos. The hosted Free check passed with a clipped window that started after zero. Local native and UI checks covered consent, offline behavior and replay. Built the managed macOS arm64 debug bundle. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [x] Enroll both of the operator's confirmed test accounts in the Free link-only Tutor preview. Verified both IDs match the hosted allowlist and billing stays unlinked.
- [x] The operator verified the installed macOS link-only Ask Tutor on NASA's launch-poll clip. Both answers and replay times passed.
- [ ] Verify link-only Ask Tutor in the final Windows installer.
- [x] Implement a local preview for link-only drafts and quizzes. Analyze one video window, save its timestamped evidence separately, then reuse the existing resumable draft queue and offline quiz grader. Local fixtures cover the full path.
- [x] Deploy the link-only draft and quiz preview to the Free test project. The uncaptioned NASA clip produced a real draft with eight timestamped citations and three source-checked quiz questions. The native library reopened the draft and graded the quiz offline. See [[Source evidence and video playback#YouTube link analysis without caption upload]].
- [ ] Run the [installed macOS replay and quiz checklist](../docs/macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos). Placement using the link-only quiz still needs its own acceptance check.
- [ ] Verify the native export and sync layout pickers on macOS and in the final Windows installer.
- [ ] Verify hourly Supabase Free cleanup and Auth deletion with a disposable identity.
- [x] Implement opt-in notes and completion sync, conflict copies, durable retries, cross-device sync layouts and consent to restore from local data under a new account.
- [ ] Verify hosted two-device sync, real account expiry and restore on Supabase Free. [Hosted sync steps](../supabase/README.md#verify-cloud-sync)

Defer intermediate interactive Windows runs until final acceptance. Keep [one verifier](../verify-windows.ps1) for prerequisites, tests and the release installer. New Node and Rust tests are picked up automatically. Use `-FinalProduct -NoLaunch` for the release installer, then run the installed-app checklist. Share `summary.json` after a pass or the full log on a failure.

Use the [macOS hosted acceptance checklist](../docs/macos-phase-3-4-acceptance.md) for the Free backend, two-library sync, expiry and explicit restore. The Windows verifier includes the checklist path in its report.

## Managed release

- [x] Ship the learner account UI with managed sign-in and email-confirmation signup. The build maintainer supplies the app's public project configuration.
- [x] Add active-draft recovery, chapter navigation and confirmed cancellation for generation conflicts.
- [x] Deploy the hosted recovery migration and updated Edge Function to the Free development project. Verified the signed-in active-job endpoint with a disposable account.
- [ ] Verify public signup email delivery and complete hosted and final installer acceptance. [Managed release](../docs/managed-cloud-release.md)

The [master specification](../CousreDetective-PLAN.md) defines the product requirements. The [directives](../directives/architecture.md) govern operations, and the [decision log](../docs/DECISIONS.md) preserves verification history.
