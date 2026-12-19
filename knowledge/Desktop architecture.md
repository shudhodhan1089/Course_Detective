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

The operator confirmed the mountain icon in an earlier installer build. A later December 14 Windows x64 log covers the outline, course run and neighboring context. It records 27 passing Node tests, 28 passing Rust tests and the unsigned NSIS installer. The lesson notes change has macOS and fixture coverage.

SQLite v4 adds private chapter notes with optional millisecond bookmarks. The desktop serializes autosaves per note, keeps text in Markdown format, and scopes every action to its parent chapter. Notes reopen offline and never enter generation inputs. Bookmark replay uses the same YouTube reachability gate and chapter end as normal playback.

SQLite v5 adds local chapter flashcards and review history. Reviews update the due time and append a review event in one transaction. A revision check prevents a repeated action from advancing a card twice. **Again** resets the interval and makes the card due in 10 minutes. **Remembered** advances from one day through a 60-day maximum. A changed question or answer resets the schedule. The operator confirmed v4 notes work offline on macOS.

SQLite v6 saves evidence-linked quizzes and attempts by course and chapter. The desktop negotiates quiz support before creating a generation checkpoint. It grades locally, reopens the latest score offline and resolves citations against the same caption set as the saved draft. Course study activity aggregates completed chapters, actual quiz results, review events and cards due from SQLite.

Phase 4 starts with local Markdown and versioned JSON exports. The native save dialog selects the destination. The app reads one course in a SQLite transaction and writes the destination atomically without replacing an existing file. The Markdown includes numbered Obsidian links to chapter headings. Exports include saved study material and source timestamps.

The native file round-trip test writes all three export formats to disk. Only the sync layout imports into a second SQLite library, where it preserves course and chapter IDs and timing. Study notes stay in the Markdown and course JSON exports. The desktop UI fixture covers menu routing and cancellation. [Native picker checklist](../docs/macos-phase-3-4-acceptance.md#6-offline-export-and-sync-layout-file-pickers)

SQLite v7 indexes caption text with FTS5. The tutor retrieves and clips up to eight matches inside the selected chapter after explicit consent, then validates returned IDs against those cues. The native response carries the local caption text and timestamps for playback. Tutor questions and responses stay in memory. The Windows verifier discovers new tests and writes its automated outcome to `summary.json` beside the transcript.

The offline study scheduler uses chapter completion and current local weekdays to forecast sessions. It stores settings per course and apportions remaining video duration, reading time and review time across the learner's daily budget. Partial playback and actual time spent are outside this calculation.

SQLite v8–v10 adds placement results, ordered course roadmaps with prerequisites, and active study sessions. Placement mastery is independent of completion. Study activity records elapsed foreground interaction time and pauses after one idle minute. It excludes playback in the separate window.

Placement is available from the course outline for captioned and link-only chapters with saved quiz questions. It uses the same evidence validation and deterministic grading as the lesson quiz, with a separate placement result per quiz. No cloud calls are needed to open, grade or retake placement.

The operator confirmed that placement worked in the installed Mac app with the uncaptioned NASA course and that the score survived an offline restart.

SQLite v11 captures opted-in notes and chapter completion with an outbox. A request keeps the same mutation ID and body until acknowledged, and downloaded pages commit with their cursor. Sync layouts preserve course and chapter UUIDs so downloaded records can apply on a second device. Layout import is additive and rejects conflicting IDs.

See [[Source evidence and video playback]], [[Free cloud and account retention]] and [architecture directive](../directives/architecture.md).
