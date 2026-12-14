# Free cloud and account retention

Supabase Free is the target for optional auth, sync and scheduled deletion. Gemini is remote inference. Verify project eligibility and quota before activation. Keep paid billing disabled, checkpoint work when free capacity is exhausted and exclude private notes from prompts by default.

Cloud accounts expire after 30 days of authenticated foreground inactivity. Reject access and stale writes after expiry, then delete private cloud data and the identity. A paused Supabase project cannot run scheduled cleanup. Enforce expiry and complete outstanding deletion on restoration before serving the affected cloud data. The local library has its own lifecycle.

The live Supabase Auth and Gemini smoke tests passed. The operator's AI Studio screenshot records 15 RPM, 250,000 input TPM and 500 RPD for Gemini 3.5 Flash Lite. Keep the smoke-test credentials in local temporary environment variables when testing and store the Gemini API key in a password manager between runs. Once deployed, a shared provider key belongs in server-side secrets. See [[Phase 0 evidence and open checks]], [[Desktop architecture]] and [retention directive](../directives/retention.md).

Phase 2 has a deployed migration, authenticated job endpoints and a caption-to-lesson adapter. The desktop reads the resulting job through native Supabase commands, stores scoped checkpoints and validated drafts in SQLite, and keeps session secrets in memory. Local tests passed. Live calls require the actual RPM, TPM and RPD limits and verified unlinked billing. [Backend notes](../supabase/README.md)

The first hosted attempt signed in and saved a queued job. It returned `503 GENERATION_DISABLED`. After setup, generation steps returned `502` and the app saved a retry time. The Supabase secret digests matched the billing flag and all three quota values. After the diagnostics deployment, the hosted log confirmed Gemini returned `401 UNAUTHENTICATED`. [Configuration and recovery](../supabase/README.md#enable-live-generation)

On December 13, the operator replaced the Gemini key and retried. The macOS screenshot shows **Draft ready** for **The Land of the Gatekeepers**, with learning objectives, caption references and the **AI-generated draft saved on this device** confirmation. The first live generation passed. Offline reopen and hosted job recovery after restart remain on the [[CousreDetective#Next session · December 14|next-session checklist]].

On December 14, a read-only SQLite query verified the live draft and all three cited cues on disk. An offline/reconnect fixture showed the saved draft and recovered the same job via status reads. The operator then reported that the real draft reopened offline on macOS and showed **Draft ready** after reconnecting. This closes the hosted draft recovery check.

The course run requires explicit consent and uses the same Supabase project and user for every step. It stops at quota waits and errors, and restarting the app leaves the run paused until the learner resumes it. SQLite and loopback fixtures verified quota recovery with the original job and idempotency key. A hosted multi-chapter test remains open.

The next Edge Function version accepts bounded context from contiguous neighboring chapters after course-wide consent. The native client checks capabilities per signed-in session, and context contributes to the existing quota calculation. The Free project still needs that function update and a two-chapter live check. [Hosted check](../supabase/README.md#verify-course-generation-with-neighboring-context)
