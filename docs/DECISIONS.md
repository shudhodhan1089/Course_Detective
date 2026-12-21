# CousreDetective decisions and verification

## 2026-12-12 · Phase 0

Use **CousreDetective** everywhere because the master specification and explicit naming requirement agree on that spelling. Preserve the headline **Videos are large and learning is a journey** and the Forest Journey visual contract. [Agent handoff plan](../PLAN.md)

### Source evidence

Use user-imported, rights-cleared SRT and WebVTT with manually supplied source metadata as the default path. A creator can export subtitles from YouTube Studio. Public viewing does not confer caption edit permissions. YouTube's Data API can supply metadata when an eligible key is available, subject to quotas and refresh/deletion rules. Keep API-derived metadata in a refreshable cache. Keep user-supplied study records in durable local storage. Any downstream use of API-sourced captions needs separate rights and terms verification. [Subtitle export](https://support.google.com/youtube/answer/2734705?hl=en) · [Caption permissions](https://developers.google.com/youtube/data/reference/rest/v3/captions/download) · [Developer policies](https://developers.google.com/youtube/terms/developer-policies) · [Quota costs](https://developers.google.com/youtube/data/determine_quota_cost)

Gemini's direct YouTube URL input is a preview for public videos. Google documents an eight-hour/day free video allowance. Output timestamps need independent validation and public availability alone does not demonstrate permission to submit the video to Gemini. Leave that path disabled until the terms and a rights-cleared comparison are verified. [Video input](https://aistudio.google.com/docs/video-understanding#youtube) · [Content submission terms](https://developers.google.com/terms#b_submission_of_content)

### Free services and constraints

- **Supabase:** Free advertises two active projects, a 500 MB database allowance, 5 GB each of cached and uncached egress, 50,000 monthly active users and 500,000 Edge invocations. Mumbai is listed. Account-specific entitlements remain unverified. Keep within the master plan's lower application budgets and monitor database, index and WAL usage. The default SMTP service limits delivery to project team addresses, so verify an eligible OAuth configuration or a free SMTP path before enabling public accounts. [Pricing](https://supabase.com/pricing) · [Regions](https://supabase.com/docs/guides/platform/regions) · [Database size](https://supabase.com/docs/guides/platform/database-size) · [Auth SMTP](https://supabase.com/docs/guides/auth/auth-smtp)
- **Gemini:** Google lists India and free Standard inference for `gemini-3.5-flash-lite` with structured output. Check the actual project in AI Studio for rate limits and any interactive verification. Verify billing is unlinked before each live feasibility test. [Model](https://aistudio.google.com/docs/models/gemini-3.5-flash-lite) · [Pricing](https://aistudio.google.com/docs/pricing#gemini-3.5-flash-lite) · [Regions](https://aistudio.google.com/docs/available-regions) · [Rate limits](https://aistudio.google.com/docs/rate-limits) · [Verification](https://aistudio.google.com/docs/verification)
- **AI audience and privacy:** Gemini's terms impose age and professional or business-use restrictions and require Paid Services for API clients offered to end users in the EEA, Switzerland or UK. Unpaid Services must exclude sensitive, confidential and personal inputs. Keep AI off where the use or audience is ineligible. Obtain informed consent about data use, and keep personal notes out of AI requests. Local learning can remain available. [Gemini terms](https://aistudio.google.com/docs/terms)
- **Cloud deletion:** Supabase Free can pause after a week of low activity, so physical deletion at the exact 30-day deadline cannot be guaranteed at zero cost when the provider is paused or read-only. Use a UTC expiry gate on private reads and writes, invalidate stale epochs, and purge on restoration before serving the affected private data. Auth deletion alone leaves issued JWTs valid until token expiry. Local learning files are outside the cloud deletion lifecycle. [Project pausing](https://supabase.com/docs/guides/platform/free-project-pausing) · [Supabase Cron](https://supabase.com/docs/guides/cron) · [Auth deletion](https://supabase.com/docs/guides/auth/managing-user-data)

### Verification ledger

| Check | Observed result |
| --- | --- |
| Source ingestion | **Passed** for repository fixtures and creator-published Sintel and NASA SRTs. Five transcript tests passed under a 64 MB Node heap cap, including 360,000 cues over 100 hours. Sintel imported 26 cues and NASA imported 49 nonempty cues. The NASA export exposed two blank timed blocks. The importer now validates and skips them. |
| macOS arm64 WKWebView | **Segment and simulated offline passed.** On macOS 27.2.1 with WebKit 22625.2.8.11.9, the original probe sought to 15 s and paused at 25.05 s. The official Sintel upload played after a 129 s seek and paused at 139.07 s. The app-scoped offline simulation disabled playback and retained the canonical fallback URL. NASA reached `PLAYER_READY` and returned `PLAYBACK_BLOCKED` during automatic playback. Actual browser launch, creator-disabled embedding and spoken caption alignment remain unverified. |
| Windows x64 WebView2 | **Segment passed, reported by the Windows operator.** Screenshots show Windows build 10.0.26300 and WebView2 159.0.4402.55. The operator confirmed `SEGMENT_PASS` on the .NET 8 probe, which emitted an MSB3277 WindowsBase warning. The probe now targets .NET 10 LTS and removes the unused WebView2 WPF wrapper before assembly resolution. The updated build and remaining playback cases need a Windows run. |
| Supabase and Gemini | **Both live smoke tests passed.** Operator terminal output confirmed Supabase sign-in, authenticated user retrieval, anonymous denial and test-session sign-out. Gemini `gemini-3.5-flash-lite` returned the requested structured result. Actual Gemini project quotas remain unrecorded. |
| Obsidian | **Project memory initialized.** The [vault index](../knowledge/CousreDetective.md) links decisions, supporting evidence and current blockers. |

The first macOS build encountered Swift actor isolation at the top-level entry point. Moving initialization to a main-actor entry point fixed compilation. Restricted launch aborted and terminal DNS could not resolve YouTube. Network-enabled runs reached player readiness, with one 15-second initialization timeout and one window visibility failure. The passing run used a visible foreground window via macOS Launch Services.

The .NET 8 support window ended. Retarget the separate Phase 0 WinForms probe and installer to .NET 10 LTS. The unused WPF reference selected by the WebView2 package caused the WindowsBase warning. The MSBuild target follows Microsoft's PowerToys implementation. [Microsoft support policy](https://dotnet.microsoft.com/en-us/platform/support/policy/dotnet-core) · [PowerToys build target](https://github.com/microsoft/PowerToys/blob/main/Directory.Build.targets#L497-L531)

The required feasibility checks passed for a rights-cleared source, native segment playback on both desktop engines, and live Supabase and Gemini access. With the operator's go-ahead, Phase 1 local desktop work began. Record actual Gemini quotas before enabling cloud generation. The remaining playback cases and source checks stay in the verification ledger.

## 2026-12-12 · Phase 1 local desktop

The desktop app uses Tauri v2 with React, TypeScript and Zustand. Its first SQLite WAL migration creates courses, video sources, chapters, caption evidence and progress. The dashboard uses the operator-provided forest highway photo, encoded as a 1920×1080 WebP bundled with the UI.

The TypeScript and Vite production build passed. Browser tests with a test bridge verified dashboard photo loading, manual course creation, caption selection, playback invocation, offline reading, progress, pinning, archive and deletion. At 680×540, the dashboard fit without horizontal overflow and Forest light mode persisted after reload. An independent SQLite test verified migration, reopen, the progress summary and cascaded deletion against the schema.

All ten Rust tests passed on arm64 macOS. Formatting and Clippy with warnings denied passed. The debug macOS application bundled successfully, launched and initialized its local SQLite database. A separate WKWebView harness streamed the official YouTube test video with the production player HTML and reached its end-of-lesson pause state. Installed-app file picker and playback interaction, the Windows desktop build, and the remaining Phase 0 playback cases still need verification.

Course creation and caption import run in one transaction. The native file-picker grant limits caption access, and the parser reads one UTF-8 SRT or WebVTT block at a time. The separate player has a platform-specific synthetic HTTPS origin and no privileged Tauri capabilities. The library keeps a timestamped browser fallback available.

The operator requested a repeatable Windows run. [verify-windows.ps1](../verify-windows.ps1) prepares the x64 MSVC environment, reuses available tools, restores locked dependencies, runs tests and lints, builds the Tauri app, and writes a local transcript. An optional NSIS build and the legacy WebView2 probe use the same command entry point. PowerShell parsing and orchestration checks passed on macOS with Windows tools simulated.

## 2026-12-13 · Native Windows verification

The first verifier run finished successfully on Windows build 10.0.26300.0 (AMD64), WebView2 159.0.4402.55, Node 26.15.0, and Rust 1.100.1. The supplied log confirms seven passing Node tests, ten passing Rust tests, formatting, Clippy, the frontend type check and Tauri build, and startup of the debug executable.

The operator then verified the Sintel course in the running Windows app. Caption import, in-app segment playback, timestamped browser fallback and offline reopening with saved captions and progress all passed. The equivalent manual check in the bundled macOS app and the Windows NSIS installer check remain open.

WinGet showed a blank child window during Rustup setup on that run and later completed. The revised verifier installs the Rustup launcher first and runs the compiler download in the verification terminal for visible progress. That revision passed a simulated check and was not part of the supplied run. [Rustup installer options](https://rust-lang.github.io/rustup/installation/other)

## 2026-12-13 · Phase 2 backend started

The local Supabase migration and Edge Function implement authenticated creation, lookup, processing and cancellation of a job for one caption segment. The service reserves a short lease and quota under a database lock. It validates Gemini's structured output and its cue references before saving a lesson. Job reads filter by owner, and cancellation and expiry reject stale writes. The server requires both free-tier attestation and configured project quotas before making a provider call.

All 22 Node unit tests passed. Deno type checking, lint and formatting passed. A disposable PostgreSQL 18.1 instance passed the migration assertions for ownership, idempotency, leases, quota pauses, cancellation and retention boundaries. The Windows verifier now discovers TypeScript as well as JavaScript unit suites and passed its simulated orchestration checks again. Tests used local fixtures and simulated responses, with zero Gemini requests.

Hosted acceptance remains pending. Record the project's actual Gemini limits before enabling live calls. [Backend verification and configuration](../supabase/README.md)

The operator reported four passes on the bundled macOS app for the same Sintel course. The transcript and progress survived offline reopening. The playback buttons still opened empty destinations while offline, which is a separate usability defect from local data retention. This closes the manual course data and connected playback checks on both platforms.

The course workspace now checks YouTube reachability before opening video or browser playback. It refreshes the check while visible, and captions and progress remain available independently. A browser regression test with simulated native responses passed for false-online reporting, recovery and a late disconnect.

The desktop now uses native Supabase sign-in and generation commands. The SQLite v2 migration preserves the existing library and adds project-and-account checkpoints and offline drafts. The lesson panel requires consent to queue and an explicit action to generate. The app revalidates section citations against local caption cues before storing results. Auth tokens live in process memory.

Eighteen Rust tests, 22 Node tests, Clippy, the frontend build and the arm64 macOS debug bundle passed. A simulated desktop flow verified sign-in, consent, queueing, one explicit generation step, sign-out and offline draft reopening. These tests made no live Gemini requests. A hosted run and a manual retest of physical network loss remain open.

The operator's first hosted attempt signed in and queued a draft. The generation step returned `GENERATION_DISABLED`. The handler returns that error before quota reservation or provider access when the gateway's configuration check fails. Which setting failed is unverified. The queued job can be retried after correcting project secrets. [Recovery steps](../supabase/README.md#enable-live-generation)

Later screenshots show two `502` generation steps after the initial `503` errors. The queued job shows one attempt and a retry time. The dashboard digests matched the expected free-only flag and the shown 15 RPM, 250,000 input TPM and 500 RPD limits. The Edge Function now logs bounded, allowlisted Gemini diagnostics and preserves its retry checkpoint. All 23 Node tests and the Deno type, lint and formatting checks passed. No live Gemini request or hosted deployment was made during diagnosis. [Recovery steps](../supabase/README.md#enable-live-generation)

The operator deployed the diagnostics and supplied a log showing upstream Gemini `401 UNAUTHENTICATED` with a successful hosted job read. The log confirms the credential failure without identifying the exact defect in the old key. The operator can smoke-test a new AI Studio Authorization key from the same Free project and update the Supabase function secret before retrying. [Recovery steps](../supabase/README.md#enable-live-generation)

Replaced the photo-based native icon with the operator's mountain artwork in PNG, ICNS and ICO formats. The macOS debug build passed with the workspace Rust toolchain and the new ICNS. The Windows ICO passed format and size checks. The Windows bundle has yet to be rebuilt for this icon.

The operator replaced the Gemini API key in Supabase and successfully generated the first live draft on macOS. The screenshot shows **Draft ready**, the lesson **The Land of the Gatekeepers**, caption references and local-save confirmation. The offline reopen and hosted recovery checks for that same draft remain pending. [Next-session checklist](../knowledge/CousreDetective.md#next-session--december-14)

## 2026-12-14 · Draft citations and initial long-course planning

A read-only check of the existing Mac library found the live draft and three matching caption references within its chapter. Draft citations now resolve through the native lesson evidence query, display local caption text and replay only the cited span. The offline/reconnect browser fixture passed with simulated native responses. It confirmed the reopened draft, read-only status recovery and the exact replay bounds. Native UI automation timed out, so a physical disconnect and live post-restart refresh remain open.

The **Plan from captions** import mode creates time- and evidence-bounded chapters in the same SQLite transaction as their captions. When a caption crosses a cut, both adjacent chapters preserve its cue ID and clip it to their bounds. Each chapter uses the current consent gate and durable generation checkpoint. A fixture reopened the first paused job and then its validated draft. Deliberate outline-context overlap, a hierarchical outline and automatic sequencing remain open.

All 21 Rust and 23 Node tests passed. Deno checks, Clippy, the disposable PostgreSQL suite, the create-mode and citation browser fixtures, and the arm64 macOS debug bundle passed. The local sandbox initially blocked Chrome and loopback or shared-memory fixtures. Those checks passed in isolated local test processes under tool approval. The Windows verifier simulation and all six ICO sizes passed. The native Windows build and install remain open. This session used no live Gemini requests.

## 2026-12-14 · Operator verification and course outline

The operator reopened the saved draft offline on macOS and confirmed **Draft ready** after reconnecting. The supplied Windows log records an AMD64 build with WebView2, 23 passing Node tests, 21 passing Rust tests, a successful unsigned NSIS installer build and the verifier's final PASS. The operator confirmed the mountain icon on Windows. These checks were for the build before the outline change.

The course workspace now builds a local hierarchy from the latest ready draft in each chapter. It groups adjacent equivalent topic titles, preserves chapter order, and exposes saved summaries, section headings, pending chapters and uncovered intervals. A saved draft refreshes the outline. The native query reads lesson metadata and draft summaries without loading caption text or making a provider call.

All 22 Rust and 23 Node tests, Rust formatting and Clippy, the frontend type check and arm64 macOS bundle passed. Browser fixtures verified offline outline navigation, refresh after a draft is saved, saved citations and caption-based chapter creation. The native query also returned the operator's existing Mac draft in a read-only check. The updated outline has yet to be verified in a native Windows build. Deliberate summarization-context overlap and resumable sequencing across chapters remain open. No Gemini requests were made for the outline work.

## 2026-12-14 · Resumable course generation

Added a foreground course run that sequences one chapter at a time through the existing generation endpoint. It counts saved drafts for the signed-in project and account, resumes an active in-course job before creating another, and reuses persisted chapter job IDs and idempotency keys. The native step rejects a changed session and waits for the saved retry time before making a request. Pause, losing the connection, or leaving the foreground stops scheduling new chapters. The current request can still save its checkpoint.

All 25 Rust and 23 Node tests, Rust formatting and Clippy, the disposable PostgreSQL checks, the production frontend build and the arm64 macOS bundle passed. A loopback fixture verified a persisted 429 checkpoint after reopen. The browser fixture verified explicit consent, restart with the same paused chapter, manual and visibility pauses, and automatic continuation to completion. The outline and offline citation regressions passed. No new migration, hosted deploy or live Gemini request was needed. Live multi-chapter verification and an updated native Windows build remain open.

## 2026-12-14 · Bounded neighboring caption context

New course-run jobs can include up to three cues and 30 seconds from each contiguous neighboring chapter, with a 3 KiB context ceiling inside the existing 48 KiB input budget. The Gemini prompt marks surrounding cues as context for continuity and omits their identifiers. Edge and native draft validation continue to use only the target chapter's cue IDs.

SQLite v3 records the format at checkpoint creation. Legacy queued keys keep their original body shape. New contextual keys require course-wide consent even when recovering a creation that may already have reached the server. The client negotiates the capability once per signed-in session and uses the legacy format with an older server. This change uses the existing Supabase schema and quota reservation.

All 28 Rust and 27 Node tests, Deno checks, Clippy, the disposable PostgreSQL suite, browser regressions and the macOS bundle passed. The Windows verifier simulation passed on macOS. The hosted Edge Function update, two-chapter live test and latest native Windows build are pending. Verification used zero live Gemini requests. [Live test steps](../supabase/README.md#verify-course-generation-with-neighboring-context)

## 2026-12-14 · Windows verification and offline chapter notes

The supplied `verification-2.log` confirms the neighboring-context build on Windows x64. All 27 Node and 28 Rust tests passed and the verifier built the unsigned NSIS installer and recorded its final PASS. The hosted two-chapter test still needs separate evidence.

Added private Markdown notes and bounded timestamp bookmarks in SQLite v4 and the desktop lesson workspace. Autosave writes in order and keeps only the latest pending change per note. The browser fixture verified offline creation, navigation during a pending write, reopen, bounded replay and delete confirmation. Native tests verified course and lesson scoping, invalid input preservation, note deletion and migration from v3 with existing progress and generation checkpoints. All 31 Rust and 27 Node tests and Clippy passed. This work used no Gemini quota.

## 2026-12-14 · Offline chapter flashcards

The operator confirmed that lesson notes work offline on macOS. SQLite v5 adds chapter-scoped flashcards and review events. **Again** schedules a ten-minute revisit and resets the interval. **Remembered** advances through 1, 3, 7, 14, 30 and 60 days. A revision check and transaction reject duplicate reviews, and changed card text makes the card due immediately. The upgrade preserves notes and progress.

All 34 Rust and 27 Node tests and Clippy passed. The browser fixtures verified creating, editing, reviewing and deleting cards offline, preserving the due schedule after reopen, chapter isolation, and the offline notes workflow. The new build still needs native Windows verification. The hosted two-chapter check remains open. No Gemini requests were used.

## 2026-12-14 · Evidence-linked quizzes and study activity

The operator verified flashcards while online. New chapter drafts can include quizzes in the same Gemini request after capability negotiation. Both Edge and native validation check that each cited caption belongs to the chapter. The original request format is retained for existing generation checkpoints.

SQLite v6 preserves notes, cards and older jobs. It saves quiz attempts idempotently and grades them offline. The v3 migration fixture now seeds the original schema before reopening it through the upgrade path. Study activity uses saved chapter completion, quiz attempts, flashcard reviews and due dates.

The 30 Node tests, Deno checks and disposable PostgreSQL checks passed. Browser fixtures verified offline grading, saved results, retakes, timestamp replay after reconnection and updated study counts. The hosted two-chapter and quiz checks and the latest Windows verification are open. This implementation used no live Gemini quota.

## 2026-12-14 · Local course export

Phase 4 starts with an offline export of a single course. Markdown includes chapter links for Obsidian, and versioned JSON includes quiz attempts and flashcard review history. The export keeps source timestamps and local study material. It excludes cloud identifiers and raw transcripts. The desktop uses a native save dialog and writes atomically to a new filename.

The integrated suite passed all 42 Rust tests, including export ordering, scope and preservation of existing files. The frontend build and macOS debug bundle passed. A browser fixture verified the export menu and native command arguments. The native save dialog still needs interactive verification. Opt-in sync, conflict recovery and automated account expiry remain open.

## 2026-12-14 · Lesson tutor, account retention and Windows verification

The tutor uses SQLite v7 full-text search to retrieve up to eight relevant captions from the selected chapter. Each request needs new consent. Native and Edge validation limit citations to those captions. Tutor reservations share the generation quota and concurrency limits and apply an additional ten-request daily allowance per learner. Account expiry and lease checks run before the server can return an answer. Tutor text is transient.

The account status read leaves activity unchanged. An eligible learner can renew explicitly. The database rejects private operations after 30 days of inactivity or an accepted deletion request. The hourly worker clears private cloud data and Auth identities and retries cleanup failures. The desktop exposes the warning, renewal and deletion confirmation. Existing local study material remains readable during and after cloud expiry.

The updated Windows verifier discovers new tests and writes an outcome summary alongside its detailed log. Five simulated runs verified normal startup, a no-launch installer build, playback reporting and both failure paths. Hosted and interactive outcomes have separate status fields.

All 44 Rust and 37 Node tests, formatting and lint checks, disposable PostgreSQL assertions and the arm64 macOS debug bundle passed. Browser fixtures verified tutor consent, timestamp replay, offline gating and account deletion confirmation with the local course still visible. The hosted tutor and scheduled cleanup, real Windows run, opt-in sync and restore remain open. Verification used zero live Gemini calls.

## 2026-12-15 · Duration-based chapters and later caption import

Pasting a YouTube link starts the duration workflow for a new course. The three, six and nine chapter presets divide integer milliseconds, carry rounding forward and end exactly at the selected duration. Editing an interior boundary changes the adjacent chapters together. Manual times and caption-based planning remain available.

The optional source lookup uses the official YouTube Data API through a Free Edge Function with a restricted server-side key. The app is configured with the public project reference at build time and sends only the validated video ID. Missing configuration, unavailable metadata and quota errors leave manual duration available. The metadata contract and fallback passed fixtures. Enabling the live endpoint and verifying it in a packaged app remain open. No live provider calls, deploy or billing changes were made. [YouTube Data API](https://developers.google.com/youtube/data/reference/rest/v3/videos/list)

An existing link-only course can now import its first authorized caption track without changing its lessons. SQLite imports captions and publishes the new track in one transaction. A malformed cue rolls back the track and an existing track cannot be replaced through this action.

## 2026-12-15 · Offline study schedule

The course outline now forecasts watch, reading and revision sessions from actual remaining chapters, chosen weekdays and a daily time budget. It saves planning preferences locally by course. Reopening after missed days reschedules incomplete work. The playback speed is an estimate. The feature uses chapter completion and does not measure elapsed study time.

All 47 Rust and 49 Node tests, Rust lint and formatting, the Deno metadata checks and the arm64 macOS debug bundle passed. Browser fixtures verified automatic suggestions, offline manual duration, edited contiguous ranges, importing captions after save, and schedule recalculation. The one-command Windows verifier picks up the new suites. A native Windows run and the Phase 3 hosted checks are still pending.

## 2026-12-18 · Phase 3 verification and release build workflow

The operator confirmed the original duration splitter. Added 4-, 5- and 7-chapter presets and tested all six choices. Placement grades existing saved questions offline and records mastery separately from completion. Roadmaps store ordered courses and prerequisites. Study activity records foreground interaction time in idempotent local sessions. It pauses on blur or idle and does not measure separate-player video time.

Rebuilt the tutor migration fixture from the original v6 SQL so it tests a real upgrade rather than setting an old version on a newer schema. The planner suite now covers 10 minutes, 2 hours, 10 hours and 100 hours. The final Windows mode simulates all prerequisite/test stages and release installer discovery. It reports a SHA-256 and keeps hosted and interactive validation pending for the final Windows run.

## 2026-12-18 · Opt-in sync and restore

The Supabase endpoint uses profile locks, epochs, idempotency receipts, tombstones and a shared storage budget. SQLite keeps unsent edits separate from frozen requests and commits each received page with its cursor. Consent binds the device to a specific cloud account. Pausing sync leaves local material and queued edits available. A new identity requires explicit consent to re-upload local notes and progress.

Portable course layout files carry course and chapter UUIDs, titles and timestamps. Import is additive and rejects conflicting IDs. A second device can apply waiting sync records after importing the matching layout. Notes and completion travel through sync.

All 58 Rust and 55 Node tests, Rust formatting and Clippy, Deno checks, disposable PostgreSQL assertions and the arm64 macOS debug bundle passed. Browser fixtures covered expanded splits, placement, roadmaps, active study display, sync consent and pause, the layout menu, scheduling, quota resume, tutor, notes and quizzes. The Windows release verifier simulation passed. Hosted Phase 3 generation, live sync and expiry, and native picker and final Windows acceptance remain open. No live provider quota was used.

## 2026-12-18 · Hosted macOS acceptance guide

Documented deployment, a two-chapter Sintel test, sync conflicts, the 25-day warning, 30-day expiry, scheduled cleanup, and explicit restore. Verified the selected Sintel chapter ranges contain 10 and 5 cues. The final Windows verifier now links to the guide in its log and summary. The release-mode simulation passed with hosted acceptance still marked pending. [macOS checklist](macos-phase-3-4-acceptance.md)

## 2026-12-18 · Managed accounts and active draft recovery

A read-only check confirmed that the reported generation conflict coincided with an earlier queued draft under the same account. The new authenticated endpoint finds a learner's active draft without returning captions. The app can open its chapter when the checkpoint exists on the device or cancel the job after confirmation. The hosted check showed that the recovery migration still needs deployment.

Managed builds read the public project configuration at packaging time. Their account form accepts email and password, and account creation waits for the learner to confirm their email before signing in. The Windows release verifier checks for managed build configuration and passed its release-mode simulation. Read-only checks confirmed the existing Free test project's Auth endpoint responds and allows email signup. Public email delivery remains unverified.

The initial verification passed 61 Rust tests, 57 Node tests, lint and type checks, disposable PostgreSQL assertions, the managed macOS release build, and browser fixtures for account setup and active-draft recovery. The account browser fixture used simulated signup and confirmed cancellation. The hosted recovery rollout and final Windows installer test remain open. [Release checklist](managed-cloud-release.md)

## 2026-12-18 · YouTube link-only Ask Tutor feasibility

Google documents public YouTube URLs as a no-charge Gemini preview and lists audio and video support for Gemini 3.5 Flash-Lite. Added a one-request developer probe using the Interactions API with the URL as a video input, stateless requests and bounded answers. All 60 Node tests passed, including three new fixtures for request shape, Free-project attestation, quota handling and timestamp bounds. The Windows verifier discovers the new tests automatically. The CLI also returned the expected blocked status without a key. Fixtures cannot establish video understanding or timestamp accuracy. [Gemini video inputs](https://aistudio.google.com/docs/video-understanding#youtube)

AI Studio required sign-in and the local process had no Gemini smoke key. A candidate with initially unavailable player captions showed captions during playback and was rejected. Browser audio review was unavailable in this session. The playback comparison remains open. Phase 4 records the acceptance checklist and the follow-on plan to reuse validated chapter evidence for tutoring, lessons, quizzes and placement. Provider audience eligibility, data usage and current Free limits gate rollout. [Project evidence note](../knowledge/Source%20evidence%20and%20video%20playback.md#youtube-link-analysis-without-caption-upload)

### Hosted follow-up

The operator signed in and approved a temporary probe when browser control became unavailable. Supabase already had the Gemini key and unlinked-billing flag. No YouTube Data API key was configured. Deployed a single short-lived function with an expiring probe token. An unauthenticated invocation returned `404` and an authorized non-POST preflight returned `405`. The one authenticated POST returned a result from Gemini 3.5 Flash-Lite. Deletion succeeded and a fresh function list confirmed only the existing `account`, `generation` and `sync` versions remained.

The input was NASA's 56-second Mars 2020 launch poll as a video URI, with three questions and no supplied caption text. Gemini returned the 10% weather-violation chance at 0:09 and the mission manager's go at 0:47. It declined the unsupported soil-temperature question. The corresponding original broadcast transcript cue starts are 36.57 seconds apart, against 38 seconds in the response. Absolute offsets on the short clip, the absence of its caption track and any burned-in text remain unverified. The URL-only Ask Tutor release gate stays open. [Short clip](https://www.youtube.com/watch?v=KKuYKc4x5xc) · [Original broadcast cues](https://commons.wikimedia.org/wiki/TimedText:Watch_NASA%27s_Perseverance_Rover_Launch_to_Mars!_(2020-07-30).webm.en-jket-87f4cc.srt)

## Link-only Ask Tutor preview

The operator confirmed that the NASA short had no captions and that the reported timestamps played the two statements. Implemented a managed preview for allowlisted Supabase Auth accounts with unlinked Gemini billing. The native client uses the saved link and chapter bounds. One stateless Gemini request processes up to two minutes, with an explicit consent step and no media download or question storage. Existing caption courses continue using their local evidence. The database reserves the shared Free request and token quotas plus a project video-window budget. Provider quota responses hold all video requests until the retry time.

The approved Free development deployment included the pending active-draft read migration required by the updated generation function and the new video quota migration. The first live clipped reply had two correct facts but returned a late weather timestamp. The retest used evidence points with a short lead-in and trailing replay time. Its ranges 0:05–0:16.528 and 0:40.858–0:54.858 both covered the previously verified moments in the NASA clip. Verified that the hosted capability disappeared after the test allowlist was unset, and that the disposable Auth identity, its tutor quota row and the temporary helper were removed. [Preview setup](../supabase/README.md#link-only-tutor-preview)

Passed 63 Node tests, 62 Rust tests, Rust formatting and Clippy, Deno checks, the PostgreSQL fixture suite and local desktop UI fixtures for link-only and caption Tutor. Built the managed macOS arm64 debug bundle with both Tutor IPC permissions. Replaced its incomplete bundle signature with a local ad-hoc signature and verified it with `codesign --verify --deep --strict`. The hosted request and local UI fixture are separate checks. The final Windows installer run and release enrollment are still open.

### Operator preview access

Enrolled only the operator's existing confirmed test account on the Free development project. Read-back verified the single-account allowlist, the unlinked Gemini billing setting, the installed video quota RPC and JWT verification on the generation function. Installed macOS testing remains pending. The rehearsal uses the uncaptioned NASA launch-poll clip as a single chapter from 0:05 to 0:55.

## Link-only drafts and quizzes · local preview

The operator passed Ask Tutor on the installed Mac app with both answers and replay ranges. The second account in the screenshot had authenticated successfully and was outside the existing preview allowlist. With the operator's approval, verified both accounts were active, appended the second ID and read back the exact two-account setting. Gemini billing remains unlinked.

Implemented video evidence extraction through the shared Free video reservation. SQLite migration 12 keeps one stable video window per chapter separate from imported transcripts. Draft checkpoints preserve their evidence type, including after captions are attached. The existing lesson and quiz workflow reuses the selected evidence and its replay links. Quiz grading and exports keep working without cloud access. The hosted Tutor function remains on its verified release. The new drafts and quizzes require an approved deployment and a real Free Gemini acceptance run.

Passed 65 Node tests, 63 Rust tests, Deno checks, Clippy and the frontend build. Local UI fixtures covered analysis consent, draft queueing, AI-derived citation replay and offline quiz grading, plus both existing Ask Tutor modes. The SQLite fixture confirmed that attaching captions preserves a queued video's evidence provenance and that the saved draft and graded quiz reopen and export correctly.

### Hosted link-only draft and quiz acceptance

Deployed the JWT-verified `generation` function to the existing Free test project using the installed video quota migration. The run used one Gemini video request for 0:05–0:55 of the uncaptioned NASA launch poll and one Gemini text request for the draft and quiz. Verified the Free configuration before and after the trial. The hosted job reached `ready` on its first generation attempt and remained ready on read-back.

Saved the live response in a temporary native SQLite library with no caption cues. The draft had two sections and eight in-window citations. The weather and mission manager references covered the previously confirmed 0:09 and 0:47 moments. The launch broadcast supported all three quiz answers. Reopened the library with no cloud calls and verified 3/3 and 2/3 on separate attempts. The desktop interface fixture passed analysis, draft, replay controls and offline grading. Built and verified the ad-hoc-signed managed macOS arm64 app. Interactive macOS playback and placement acceptance are pending. [Launch broadcast transcript](https://www.techbriefs.com/component/content/article/37333-watch-live-the-mars-2020-perseverance-launch) · [macOS checklist](macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos)

The test checked access before and after temporary enrollment. Restored and verified the two-account allowlist, removed the disposable identity and test helper, and confirmed Auth, profile, generation-job and per-user tutor rows were gone.

## Link-only placement

The operator verified the NASA draft, replay and offline quiz in the installed macOS app. The course outline hid placement behind a captions check even though native placement already validates saved video-derived quizzes. Removed that check and kept the existing course outline placement control, grading and storage. Placement uses saved questions offline with zero additional Gemini calls and keeps mastery separate from chapter completion and regular quiz attempts.

All 63 Rust tests passed, including placement from video-derived questions before and after caption attachment. Desktop interface fixtures covered the link-only empty state, refresh after draft generation, offline scoring and the captioned placement flow. The operator later confirmed that placement worked offline on macOS and that its score persisted after reopening. [macOS placement steps](macos-phase-3-4-acceptance.md#link-only-placement)

## Offline export and sync-layout verification

Added a test that exercises the native file writing and bounded file reading paths with two disposable SQLite libraries. Markdown and course JSON retained the test note, and the sync layout preserved course ID, chapter ID and timing. Oversized files and ordinary course exports were rejected without importing extra courses. The offline desktop fixture verified export and import routing, cancellation and invalid-file feedback. The macOS execution session lacked interactive GUI access, so confirmation of the actual native dialogs remains open on macOS and Windows. The Windows verifier picks up the Rust test through its existing full-suite command. [Native picker checklist](macos-phase-3-4-acceptance.md#6-offline-export-and-sync-layout-file-pickers)

All 64 Rust tests, formatting, Clippy, frontend type checking and the rebuilt macOS arm64 test bundle passed. The bundle passed ad-hoc signature verification.

The operator then passed Markdown, JSON and sync-layout exports and offline layout import in the installed macOS app. The Windows native-dialog check remains part of final installer acceptance.

## Hosted hourly account cleanup

The Free test project had the retention worker installed and `pg_cron` disabled. Enabled the built-in extension and used one confirmed disposable Auth identity. Seeded a queued draft, a synced note and chapter completion through the existing app endpoints. The hosted API reported the warning after 25 days of simulated inactivity and denied private sync and draft reads at 30 days. A bodyless activity POST from the initial harness returned HTTP 400. The smoke test enrolled the same fixture with draft queueing and verified its retention state through the account status route.

An actual Cron run at 15:50 UTC deleted the disposable identity. Its temporary SQL guard refused to run in the presence of any other due profile and asserted exactly one successful deletion. Verified the identity, profile, draft, sync account, two records and two receipts were removed. Password sign-in and the old JWT were rejected. The temporary Cron job was removed. All local PostgreSQL regression suites passed.

After the disposable run passed, activated the operator-approved permanent schedule at `0 * * * *` UTC and verified its active state, worker and database privileges. The first normal tick is separate from the completed disposable run. No Gemini request was made. Hosted two-library restore and the installed-app explicit deletion flow remain separate checks. [Supabase Cron run history](https://supabase.com/docs/guides/cron)

### First permanent run and sync enrollment fix

Supabase recorded the first permanent `cousredetective-account-retention` run as `succeeded` at 16:00 UTC on December 19. The job still uses `0 * * * *`. [Supabase Cron run history](https://supabase.com/docs/guides/cron)

The native sync smoke test reproduced HTTP 400 on the bodyless account enrollment POST. The hosted Edge gateway presented an empty stream, and the account handler treated its presence as a supplied payload. Updated the handler to accept empty streams and reject any actual bytes. The regression fixture covers an empty enrollment and deletion request and rejects a nonempty payload even when its length header claims zero. With operator approval, deployed the one-file change to the Free test project using the existing account bundle dependencies. The function remained JWT-verified. All 65 Node tests and Deno checks passed.

### Hosted two-library sync and restore

Ran the actual native sign-in and sync commands with two isolated app states and SQLite databases on the Mac. Verified sync opt-in, note and completion transfer, offline edit conflict copies, and deletion with a stale local edit saved under a new ID. The first disposable account was aged to 30 days. Sync returned HTTP 403 and the local note and progress records stayed readable after reopening. A guarded execution of the same retention worker purged the first account and its private cloud rows. Its old password could no longer sign in.

The replacement account initially had no restored data in its clean receiver library. Explicitly enabling upload from the surviving source library restored two notes with their timestamps and the completed chapter. The native delete command then signed out the replacement account and preserved its local data. The guarded worker removed the replacement account and verified both disposable identities and all their sync rows were gone. Native regression tests and the local PostgreSQL suites passed. The trial used the native application methods with an automated runtime, independently of installed GUI or Windows acceptance. No Gemini requests were made.

## Phase 4 duration lookup and Phase 5 release verification

Deployed `source-metadata` on the Supabase Free test project. Its only input is a validated public YouTube video ID. Verified invalid-ID rejection and the disabled response while the server-side key is absent. Managed desktop builds now default to their packaged project for lookup. The actual macOS Rust command returned the expected manual fallback. The browser fixture covered duration suggestions, a changed link, edited chapter boundaries and offline creation. Live automatic duration remains gated on the restricted YouTube Data API key. [Metadata setup](../supabase/README.md#optional-youtube-duration-lookup)

Verified the Free Gemini configuration and used one disposable account for two captioned Sintel drafts with neighboring context. Both jobs were ready on their first attempt and each returned three questions with in-chapter citations. Verified active-job recovery and cancellation. The first tutor question used a chapter that lacked its answer. Retested with the second chapter and confirmed the tutor identified a dragon and cited its chapter. The test account and its drafts were deleted. No paid capacity was used. [Sintel license](https://durian.blender.org/about/)

All 65 Node tests, 64 Rust tests, Clippy, formatting and frontend type checks passed. Added native transcript coverage for the 10-minute, two-hour and ten-hour cases while retaining the check beyond 100 hours. Desktop fixtures passed keyboard navigation, visible focus, Forest theme persistence and reduced motion. Built the managed Apple silicon `0.1.0` release preview and verified its local signature, archive and SHA-256. The bundle contained no video, audio or AI model files. The installed-app checklist is linked from the final Windows verifier. Native interactive performance, public signup email and Windows runtime verification remain release gates. [Installed-app acceptance](installed-app-acceptance.md)

The Apple silicon verification ran on macOS 27.3 with 16 GB of RAM. The session lacked an interactive GUI, so the recorded accessibility results are from the desktop frontend fixture. The official Intel Rust download stalled, and the ranged retry timed out. Retained the original partial download for a later universal build. The hosted config preview did not establish custom SMTP status, and no external signup email was sent. The final read-back still showed that the restricted YouTube key was absent.

### Live duration lookup passed

After the operator saved the restricted YouTube key, the deployed Free function returned HTTP 200 for NASA's Mars 2020 launch-poll clip with a 56-second duration and the original creator. The actual managed macOS lookup command returned the same duration. The desktop form fixture used that live response to fill `0:56` and save four 14-second chapters without a caption file. Verified the existing release bundle's signature. Confirmation in the installed app window remains open. No Gemini requests were made. [NASA test video](https://www.youtube.com/watch?v=KKuYKc4x5xc)

## CourseDetective rename

Renamed the displayed product, desktop packages, binaries, player, export filenames, verification tools and release instructions to **CourseDetective**. Kept the existing Tauri application identifier so the renamed build finds the same SQLite library and WebView data directory. The managed build uses the existing Supabase project and configuration keys. The Windows verifier reads the artifact names from Tauri configuration.

All 64 native tests and 65 Node tests passed. Built and signature-checked the renamed Apple silicon release bundle and verified its archive and checksum. Compared the new and previous bundle identifiers and verified hosted sign-in and authenticated capabilities with a disposable user, then removed that user. The session lacked Computer Use permissions for the installed Mac duration check. Windows installer execution remains part of final acceptance. [Tauri application identifier](https://v2.tauri.app/reference/config/#identifier)

The operator subsequently confirmed that automatic lookup in the installed CourseDetective Mac app displayed `0:56` for the NASA test clip.

## Phase 5 universal macOS release preview

The Intel Rust target finished installing on retry. Built the managed macOS `0.1.0` preview with both `arm64` and `x86_64`, retaining the existing application identifier. Verified the ZIP checksum, both executable architectures, and the ad-hoc signature of the extracted bundle. The executable linked only system dynamic libraries. The bundle contained no video, audio or local AI model files. All 64 optimized Intel-targeted native tests passed on Apple silicon under Rosetta. The preview uses local signing and has no notarization. [Local preview ZIP](../.tmp/phase5/release/CourseDetective-0.1.0-macos-universal.zip)

Installed-app startup, idle memory, playback memory and interactive Intel verification remain open. Computer Use was unavailable on the verification host. Windows installed-app verification stays with the final build. A read-only hosted Auth check confirmed email signup is enabled and confirmation is required. The operator deferred the SMTP setup and external confirmation email test. This verification used no Gemini quota. [Installed-app acceptance](installed-app-acceptance.md) · [Managed release](managed-cloud-release.md)

The operator subsequently passed playback, browser fallback and offline reopening in the installed universal Mac preview. All three startup times were under one second against the three-second target. Reported peak playback memory was about 337 MB against the 500 MB target. Steady idle memory, WebKit process attribution and the running architecture were not reported. Installed Intel runtime and final Windows acceptance remain open.

### Hosted signup and first-launch behavior

The operator configured SMTP and reported that signup worked from the installed macOS app. They also confirmed that both Mac packages reopen the existing courses on the same account. The bundles share one application identifier, and the app opens its SQLite database in that account's application data directory. The release ZIPs passed archive, checksum and package-content checks. Neither contained a library database, video, audio or model files. The new SQLite regression passed for both a fresh data directory and reopening an existing one. [First-launch and upgrade checks](installed-app-acceptance.md#check-first-launch-and-upgrade-on-macos)

All 65 Node tests and all 65 optimized Rust tests on each macOS architecture passed, with the Intel suite running under Rosetta. The sandbox blocked native test loopback sockets and the PostgreSQL shared-memory fixture. Both suites passed with local permissions. Rust formatting, Clippy, frontend and Edge Function type checks, disposable PostgreSQL assertions, and a simulation of the final Windows verifier with the renamed installer also passed. Computer Use was unavailable. A packaged first launch in an unused macOS account, idle memory with WebKit attribution, interactive Intel acceptance and the final native Windows run remain open.

### Apple silicon release scope

The operator deferred Intel macOS releases. The current Mac release candidate is the Apple silicon `0.1.0` preview. On arm64 macOS 27.3, verified the ZIP SHA-256, extracted bundle signature and arm64 executable. The extracted app contained no local library database, media or model files. The native fresh-library and reopen regression passed again. First launch from a fresh macOS account and idle dashboard memory remain pending. Computer Use permission was unavailable and there was no running CourseDetective process to sample. [Apple silicon ZIP](../.tmp/phase5/release/CourseDetective-0.1.0-macos-arm64.zip) · [Installed-app checks](installed-app-acceptance.md)

The operator then opened the packaged Apple silicon build in a fresh macOS account and saw an empty library. The idle Activity Monitor screenshot shows 35.0 MB for the app, 13.8 MB for Graphics and Media, 5.5 MB for Networking and 54.6 MB for the Tauri WebView. The visible app and helper rows total 108.9 MB against a target of under 200 MB.

### Final Windows verification handoff

The final verifier now writes the app, Windows and WebView2 versions, CPU architecture, and the installer's checkout-relative path and SHA-256 to `summary.json`. The PowerShell test on macOS simulated prerequisite installation and the renamed NSIS build. It verified the installer path and digest, rejected missing managed configuration and left hosted and installed-app checks pending. All 65 Node tests and frontend type checking also passed. The real installer build and installed-app run require Windows x64. [Windows verifier](../README.md#one-command-windows-verification)

### Windows x64 installed release verification

The first native final run stopped at `release_configuration`. The rerun with the two public build values completed on Windows `10.0.26300.0` with WebView2 `159.0.4402.72`, Node `26.15.0` and Rust `1.100.1`. All 65 Node tests, 65 Rust tests, Rust formatting, Clippy, frontend type checking and the release Tauri build passed. The transcript and summary agree on the unsigned `CourseDetective_0.1.0_x64-setup.exe` and SHA-256 `B88DD88BEFEBD12D268C6F5858CCE8F17944D685E417CDE3D6FCBFF02ADBDEC7`.

The operator reported a successful installation and an overall pass on the installed-app checklist. The NASA clip showed `0:56` automatically. Reported startup was under 1 second, peak idle memory was 97 MB and lesson playback was about 205 MB. All three measured values met their targets. The summary records only the automated run. Installed-app results came from the operator, who did not itemize WebView2 processes in the measurements. [Installed-app acceptance](installed-app-acceptance.md)

## Version 0.1.1 distribution preparation

The operator confirmed redistribution permission for the supplied forest-road wallpaper and mountain icon. Bundled the Inter, Manrope and Source Serif 4 license notices. Added an offline-capable first-launch privacy and terms screen, with a versioned acceptance and a persistent sidebar link. The frontend fixture confirmed the consent, links, reopening and version change behavior. The optimized build now requires the packaged Supabase project and publishable key regardless of the opt-in flag. Verified that missing configuration fails the build guard and the extracted Apple silicon binary contains the expected public settings. Its ZIP checksum and ad-hoc signature passed verification. [Managed release](managed-cloud-release.md)

With operator approval, deployed `generation` version 28 with JWT verification. A backup command resolved to the linked checkout and restored the previous function files there. Saved that baseline as the rollback copy, reapplied the two local changes, reran the focused tests, and deployed the verified source. The existing tester list now gates caption drafts, caption tutor, video evidence, and video tutor. A disposable account was blocked before email confirmation, signed in after confirmation, and was denied at all five AI entry points. The test account was removed. No email or Gemini call was sent.

With separate operator approval, deployed `source-metadata` version 3. The backend returns an embed eligibility header based on YouTube's Made for Kids and embeddable fields. The existing metadata response stays compatible. The refreshed Apple silicon binary requires that header for in-app playback. The hosted NASA call verified `0:56` and eligibility. All 67 Node tests, 65 Rust tests, Clippy, formatting and frontend and Edge Function type checks passed. The updated Windows verifier built a simulated `0.1.1` installer. Both platforms still need an installed `0.1.1` smoke test, and the Windows release package needs its native build. The macOS local preview is ad-hoc signed. Trusted signing and desktop update delivery remain open for unrestricted public distribution. [Distribution handoff](managed-cloud-release.md#prepare-the-download-page)

The operator subsequently reported passing the installed-app tests on macOS and Windows. The native Windows `0.1.1` summary reports PASS, and its transcript confirms 67 Node and 65 Rust tests passed. The installed-app outcomes come from the operator's report.

### Automatic AI approval by verified email

The generation function can authorize a learner when Supabase Auth returns their confirmed address and it matches the maintainer's eligibility roster. Review happens before adding an address to the roster. A member can then sign up independently and receive approval at email confirmation and sign-in. The gate rechecks access on each request, with the existing UUID roster and quota checks still applied. The implementation passed 68 Node tests and Deno checks for all four Edge Function entry points.

With operator approval, deployed generation version 29 to Supabase Free with JWT verification. The first smoke test timed out and the cleanup check initially misread the CLI's digest field. Verified the temporary roster by its digest and confirmed cleanup before rerunning. The completed live test denied sign-in before confirmation, denied AI use after confirmation while unrostered, granted AI capabilities when the email appeared on the roster, and revoked access for the same signed-in session after roster removal. Verified deletion of the disposable account and the temporary roster, and matched the existing UUID roster digests before and after. The test used no Gemini requests.

### Long YouTube video diagnostic

The operator reported that link-only evidence failed for the public micrograd tutorial `VMj-3S1tku0`. An approved, expiring Supabase Free diagnostic replayed the deployed generation v34 video evidence request and validator. Gemini 3.5 Flash-Lite returned HTTP 503 with a high-demand message for 0:00–2:00, 10:00–12:00 twice, and 10:00–10:50. The same model returned HTTP 200 and seven validated citations for the NASA control at 0:05–0:55. The Karpathy responses failed before citation validation. None returned HTTP 429. The provider did not identify why this source failed. The temporary endpoint refused an unauthenticated POST and an authenticated GET. After removal, the function list showed the same four baseline versions. The conditional whole-chapter build remains blocked by the failed provider test.

The captioned screenshot shows an independent local validation error. The 48:37 duration-based chapter exceeds the 20-minute caption-generation cap. A local read of the supplied SRT found 4,183 cues. A payload budget calculation using the app’s chapter-planning and serialization limits estimated 16 caption-planned chapters at up to 35,508 bytes each. All nine equal-duration chapters were above 48 KiB in the same estimate. The installed app and hosted Gemini were not exercised with this SRT. The current workflow is a new course with **Plan from captions**.

### Resumable study generation for long chapters

Added internal generation segments without changing saved chapters. Runtime verification with the supplied Karpathy SRT produced six internal requests inside the existing 48:37 chapter. The largest serialized request was 36,497 bytes. SQLite commits each result and its citations independently. Quota and temporary provider failures preserve the next step. The chapter overview uses representative segment summaries, while the generated study sections retain timestamps across the chapter and the quiz can be graded offline. The supplied SRT was used locally.

The ten-hour planning fixture reaches the original chapter endpoint with contiguous video windows of at most two minutes. The new Free quota admits 90 video evidence requests per eligible account per Pacific day while preserving global limits and the old Tutor allowance. Acknowledgement removes input and result payloads from new opt-in cloud jobs after local validation and save. A SQL test finished and acknowledged 300 jobs while keeping their accounted cloud storage below 350 KB. At 90 windows per day, ten hours requires at least four Pacific quota days. Actual provider availability may extend or block it.

All 70 Rust tests, 71 Node tests, eight PostgreSQL suites, frontend build, Clippy and the Edge Function type checks passed. The macOS arm64 preview was built and signature-checked. Local fixtures verified quota recovery after reopening, offline grading, and legacy flows. On Supabase Free, applied both migrations and deployed JWT-protected generation v35. The live test checked the deployed approval gate, then used an isolated temporary function for one NASA video analysis and one real video-derived draft. Gemini returned eight observations, two sections and three questions with validated citation IDs. The deployed function acknowledged the saved draft twice and rejected replay of the acknowledged job. Removed the disposable account and temporary function. Live long-video and this preview’s Windows installed-app acceptance remain pending.
