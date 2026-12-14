# Desktop architecture

The desktop uses Tauri v2, React and TypeScript. Native Rust commands persist courses, chapters, caption evidence and progress in SQLite WAL. The application keeps local study material available offline. Cloud account retention has its own lifecycle.

1. Directives set inputs, behavior and acceptance.
2. Desktop commands and Supabase Edge routes orchestrate bounded actions and persist checkpoints.
3. Native Rust, TypeScript helpers and database transactions execute deterministic work.

Use Forest Journey throughout the interface. The dashboard hero uses the operator-provided forest highway photograph, stored as a compressed local WebP in `apps/desktop/public/forest-journey.webp`. The separate native player has no privileged IPC. The operator verified Sintel caption import, in-app segment playback, timestamped browser fallback and offline reopen with persisted captions and progress on both Windows and macOS. On macOS, playback and browser controls still opened windows after the internet connection was lost. The offline library itself remained usable.

The workspace now checks YouTube reachability while visible and immediately before opening either playback destination. The false-online, recovery and late-disconnect regression passed against simulated native responses. A physical disconnect retest is pending.

Run [verify-windows.ps1](../verify-windows.ps1) from a Windows x64 checkout for the shared prerequisites, tests, Tauri build and launch. The Windows report is stored under `.tmp/windows-verification/`. See the [Windows verification instructions](../README.md#one-command-windows-verification).

The first Windows run finished with seven passing Node tests and ten passing Rust tests. WinGet's Rustup child window was blank during installation before the run resumed. The verifier now separates the Rustup launcher installation from the compiler download so that the download reports progress in the main terminal. The progress revision passed a simulated check.

The native icon uses the operator's mountain artwork. The PNG, macOS ICNS and Windows ICO passed format and size checks, and the macOS debug bundle rebuilt with the new icon. The forest highway photo remains the dashboard artwork.

On December 14, draft citations began resolving against the same local, lesson-scoped cues used to generate the draft. Each timestamp opens the caption without a connection. Replay uses the clipped caption range and the existing YouTube reachability check.

Phase 3 starts with **Plan from captions** for new courses. The importer streams one caption track, plans ordered chapter windows against time and prompt budgets, and saves chapters and caption evidence together. A cue spanning a chapter boundary keeps its ID in both lessons and is clipped for each one. The existing consent, quota and SQLite checkpoint flow handles each chapter.

The workspace **Course outline** uses the latest ready draft per chapter. It groups adjacent matching titles, keeps summaries and section headings under each chapter, and separates pending chapters and uncovered intervals. It reads SQLite and updates when a draft is saved.

**Generate course drafts** runs one chapter at a time while the course is open and visible. It uses account-scoped SQLite checkpoints and the single-chapter job API. It resumes an active chapter in the course before creating another job, then skips completed chapters. Progress survives restart.

SQLite v3 records the request format on each checkpoint. With course-wide consent and an Edge Function that advertises context support, new jobs can include up to three boundary cues from each contiguous neighbor within 30 seconds. The draft keeps only its own cue IDs as citation evidence. Older servers and queued legacy jobs continue on the existing format.

The operator confirmed the mountain icon in the Windows installer build. The December 14 log records the Windows x64 build and installer before the outline change. The new outline has native SQLite and macOS fixture coverage.

See [[Source evidence and video playback]], [[Free cloud and account retention]] and [architecture directive](../directives/architecture.md).
