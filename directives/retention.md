# Cloud retention

Use server UTC and update activity only for qualifying authenticated foreground actions. Show the expiry warning at day 25. At 30 days, deny private serving and invalidate stale work with the account epoch. Run hourly cleanup and the same deletion workflow for explicit delete-now requests.

Recheck expiry under lock and run idempotent cleanup. Delete private records, snapshots, transcripts, jobs and references before deleting auth identity. Keep independently authorized shared content only while eligible under its own activity window. When Supabase resumes after pausing, apply expiry and complete pending purge before serving affected private data. Keep local files and progress.

Verify with a fake clock at 29d23h and 30d, against an actual scheduled test function, and against partial deletion, stale JWTs, restored service and local preservation.
