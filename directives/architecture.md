# Architecture

Start each project task at the [Obsidian project index](../knowledge/CousreDetective.md) for decisions, prior test evidence and open work. Read the linked notes before changing the implementation and update them after meaningful work. [Project memory workflow](../knowledge/Project%20memory%20workflow.md)

Use [the master specification](../CousreDetective-PLAN.md) and [phase sequence](../PLAN.md) to select the current work. Read the relevant domain directive and its entry criteria before implementation.

- **Directives** hold product and operations procedures. Changes to the product contract belong in the master specification.
- **Orchestration** checks authorization and current state, calls bounded execution steps, and persists checkpoints through desktop and Edge commands. A verified phase gate precedes the next phase.
- **Execution** uses native Rust and SQLite for desktop persistence and Supabase Edge and Postgres for authenticated cloud transactions. Reusable helpers live in `execution/`. Put shared versioned schemas in `packages/schemas/`.

Keep user learning and offline data in SQLite WAL. Treat optional sync and compute as failure-prone, with separate cloud and local lifecycles. Keep provider credentials and service-role operations server-side. Limit remote playback to an isolated native WebView with no privileged IPC. Sanitize Markdown and treat all user, provider and transcript input as untrusted.

Review dependency, billing and security implications of design changes before wiring them into the app. Record decisions, errors, actual verifications and open gates in [DECISIONS.md](../docs/DECISIONS.md).
