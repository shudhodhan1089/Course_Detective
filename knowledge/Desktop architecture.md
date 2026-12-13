# Desktop architecture

The desktop uses Tauri v2, React and TypeScript. Native Rust commands persist courses, chapters, caption evidence and progress in SQLite WAL. The application keeps local study material available offline. Cloud account retention has its own lifecycle.

1. Directives set inputs, behavior and acceptance.
2. Desktop commands and Supabase Edge routes orchestrate bounded actions and persist checkpoints.
3. Native Rust, TypeScript helpers and database transactions execute deterministic work.

Use Forest Journey throughout the interface. The dashboard hero uses the operator-provided forest highway photograph, stored as a compressed local WebP in `apps/desktop/public/forest-journey.webp`. The separate native player has no privileged IPC. The arm64 macOS bundle launched and initialized its local library. Installed-app playback and the Windows desktop build remain open.

Run [verify-windows.ps1](../verify-windows.ps1) from a Windows x64 checkout for the shared prerequisites, tests, Tauri build and launch. The Windows report is stored under `.tmp/windows-verification/`. See the [Windows verification instructions](../README.md#one-command-windows-verification).

See [[Source evidence and video playback]], [[Free cloud and account retention]] and [architecture directive](../directives/architecture.md).
