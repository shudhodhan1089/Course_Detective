# CousreDetective project memory

> Videos are large and learning is a journey

CousreDetective is a macOS and Windows learning application with the Forest Journey theme. Both platforms passed the Phase 1 manual checks for caption import, playback, browser fallback and offline data retention. The macOS playback control fix passed a simulated regression test. The first live Phase 2 draft reached **Draft ready** and was saved on the Mac after the operator replaced the Gemini key. See [[Free cloud and account retention]] for the evidence and pending restart check.

- [[Phase 0 evidence and open checks]] records what passed and what would close the current gate.
- [[Desktop architecture]] covers the three-layer design, native runtime, local database and interface.
- [[Source evidence and video playback]] covers authorized transcript import, YouTube embeds and evidence validation.
- [[Free cloud and account retention]] covers provider constraints, inference consent, quotas and deletion.
- [[Project memory workflow]] explains how to maintain this vault before and after engineering work.

## Next session · December 14

- [x] Reopen **The Land of the Gatekeepers** with the Mac disconnected, then reconnect and confirm **Draft ready**. The operator confirmed both checks on macOS.
- [x] Show readable draft citation timestamps, local caption text and replay controls. The citation bounds and offline display passed fixture checks.
- [x] Start Phase 3 with local automatic chapter planning and resumable per-chapter jobs. Verify a paused first job and its validated draft across restarts with fixtures. See [[Desktop architecture]] for the next pipeline steps.
- [x] Run the combined Windows verifier and check the mountain icon in the packaged app. The verification log confirms the installer build and passing automated tests. The operator confirmed the installed icon.
- [x] Build a local course outline from saved draft summaries. Group adjacent matching topics, show pending chapters and uncovered intervals, and refresh the outline after a draft is saved.
- [x] Add resumable sequencing across chapters with a foreground run, a pause control and saved quota checkpoints. Fixture testing used no live Gemini quota.
- [x] Add bounded neighboring-caption context to new course runs while keeping citations within each chapter. Verify legacy jobs and the SQLite upgrade locally.
- [ ] Deploy the updated Edge Function to the Free test project and verify a two-chapter live run. [Live test steps](../supabase/README.md#verify-course-generation-with-neighboring-context)
- [ ] Verify the latest build and installer on native Windows x64. The current verifier simulation passed on macOS.

The [master specification](../CousreDetective-PLAN.md) defines the product requirements. The [directives](../directives/architecture.md) govern operations, and the [decision log](../docs/DECISIONS.md) preserves verification history.
