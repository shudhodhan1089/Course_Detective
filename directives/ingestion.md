# Source ingestion

After Phase 0, accept validated YouTube watch, short and playlist URLs. Store canonical source and creator references. Use rights-cleared imported UTF-8 SRT/VTT and manual chapters as the baseline. Official metadata is optional and cached according to its terms. The timestamp format, source identity, permission and duration are inputs.

Read cues incrementally, normalize times to integer milliseconds and preserve order, overlap and provenance. Validate timestamps and text. Stage the full import transactionally so a malformed late cue cannot leave a partial published course. Expose missing captions with transcript import and manual chapter actions. Use the official stream for playback with an external browser fallback.

Verify parser fixtures, attribution, canonical URL rejection, malformed or unavailable sources and bounded playback before enabling a source adapter.
