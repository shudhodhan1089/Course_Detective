# Free cloud and account retention

Supabase Free is the target for optional auth, sync and scheduled deletion. Gemini is remote inference. Verify project eligibility and quota before activation. Keep paid billing disabled, checkpoint work when free capacity is exhausted and exclude private notes from prompts by default.

Cloud accounts expire after 30 days of authenticated foreground inactivity. Reject access and stale writes after expiry, then delete private cloud data and the identity. A paused Supabase project cannot run scheduled cleanup. Enforce expiry and complete outstanding deletion on restoration before serving the affected cloud data. The local library has its own lifecycle.

The live Supabase Auth and Gemini smoke tests passed. The Gemini project quotas are still open. Keep the smoke-test credentials in local temporary environment variables when testing and store the Gemini API key in a password manager between runs. Once deployed, a shared provider key belongs in server-side secrets. See [[Phase 0 evidence and open checks]], [[Desktop architecture]] and [retention directive](../directives/retention.md).
