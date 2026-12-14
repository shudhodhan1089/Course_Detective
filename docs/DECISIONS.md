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
