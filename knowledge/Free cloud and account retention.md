# Free cloud and account retention

Supabase Free is the target for optional auth, sync and scheduled deletion. Gemini is remote inference. Verify project eligibility and quota before activation. Keep paid billing disabled, checkpoint work when free capacity is exhausted and exclude private notes from prompts by default.

Cloud accounts expire after 30 days of authenticated foreground inactivity. Reject access and stale writes after expiry, then delete private cloud data and the identity. A paused Supabase project cannot run scheduled cleanup. Enforce expiry and complete outstanding deletion on restoration before serving the affected cloud data. The local library has its own lifecycle.

The live Supabase Auth and Gemini smoke tests passed. The operator's AI Studio screenshot records 15 RPM, 250,000 input TPM and 500 RPD for Gemini 3.5 Flash Lite. Keep the smoke-test credentials in local temporary environment variables when testing and store the Gemini API key in a password manager between runs. Once deployed, a shared provider key belongs in server-side secrets. See [[Phase 0 evidence and open checks]], [[Desktop architecture]] and [retention directive](../directives/retention.md).

Phase 2 has a deployed migration, authenticated job endpoints and a caption-to-lesson adapter. The desktop reads the resulting job through native Supabase commands, stores scoped checkpoints and validated drafts in SQLite, and keeps session secrets in memory. Local tests passed. Live calls require the actual RPM, TPM and RPD limits and verified unlinked billing. [Backend notes](../supabase/README.md)

The first hosted attempt signed in and saved a queued job. It returned `503 GENERATION_DISABLED`. After setup, generation steps returned `502` and the app saved a retry time. The Supabase secret digests matched the billing flag and all three quota values. After the diagnostics deployment, the hosted log confirmed Gemini returned `401 UNAUTHENTICATED`. [Configuration and recovery](../supabase/README.md#enable-live-generation)

On December 13, the operator replaced the Gemini key and retried. The macOS screenshot shows **Draft ready** for **The Land of the Gatekeepers**, with learning objectives, caption references and the **AI-generated draft saved on this device** confirmation. The first live generation passed. See the [[CousreDetective#Phase 3|Phase 3 checklist]] for the later hosted tests.

On December 14, a read-only SQLite query verified the live draft and all three cited cues on disk. An offline/reconnect fixture showed the saved draft and recovered the same job via status reads. The operator then reported that the real draft reopened offline on macOS and showed **Draft ready** after reconnecting. This closes the hosted draft recovery check.

The course run requires explicit consent and uses the same Supabase project and user for every step. It stops at quota waits and errors, and restarting the app leaves the run paused until the learner resumes it. SQLite and loopback fixtures verified quota recovery with the original job and idempotency key. A hosted multi-chapter test remains open.

The next Edge Function version accepts bounded context from contiguous neighboring chapters after course-wide consent. The native client checks capabilities per signed-in session, and context contributes to the existing quota calculation. The Free project still needs that function update and a two-chapter live check. [Hosted check](../supabase/README.md#verify-course-generation-with-neighboring-context)

Quiz-capable clients request a quiz as part of the same Gemini draft call. The quota estimate includes the quiz prompt, old checkpoints keep the original request format, and the Edge Function checks every citation against the target chapter. Attempts are graded and stored locally. The quiz path passed fixture tests and still needs the hosted Free check. [Hosted quiz check](../supabase/README.md#verify-a-generated-quiz)

Tutor calls share the existing Free Gemini quota ledger with generation. They have an additional daily allowance per learner and recheck the account and lease before returning validated citations. The account function has a read-only activity status, an explicit renewal action and a confirmed deletion route. The cleanup worker marks the account as expired and retries dependent deletion under the profile lock. It preserves anonymous quota reservations through Auth deletion. Disposable database tests cover warning, expiry, late writes and retries. See [[Free cloud and account retention#Hosted scheduled cleanup|hosted results]].

The sync endpoint authenticates every request and binds mutations to the current profile epoch. Notes, progress, tombstones and idempotency receipts count toward the same storage ceiling as generation. The retention worker removes them with the expired account. A new identity can receive saved local notes and progress only after the learner explicitly enables upload. [Hosted sync check](../supabase/README.md#verify-cloud-sync)

## Hosted scheduled cleanup

Supabase Free showed the 25-day warning and blocked private sync and generation reads at 30 days. A scoped Cron run at 15:50 UTC on December 19 succeeded. It removed the disposable Auth identity, profile, queued generation job, sync account, note, completion record and both sync receipts. Password sign-in and the old token were rejected afterward. The temporary job was removed.

With operator approval, registered `cousredetective-account-retention` at `0 * * * *` UTC. Supabase recorded the permanent job’s first run as `succeeded` at 16:00 UTC on December 19. The earlier 15:50 run verified actual disposable account deletion. These checks spent no Gemini quota. [Hosted retention check](../supabase/README.md#verify-account-retention)

## Hosted sync and restore

The hosted account function initially rejected the desktop’s empty sync enrollment POST. The Edge gateway exposed an empty stream and the handler treated it as a payload. The deployed Free test fix accepts empty streams and rejects actual bytes with JWT verification active.

Two isolated native app states on one Mac synchronized a timestamped note and chapter completion against Supabase Free. Concurrent edits produced two separate notes, and a deletion preserved a stale edit under a new local ID without restoring the deleted record. Aging the first disposable account blocked private sync. The worker removed the identity and private data. The original local library retained two notes and its completed chapter after reopening. A clean library under a separate account stayed empty until the learner explicitly authorized upload from the retained library. It then received both notes and completion. The native explicit deletion command signed out the second account and preserved local data. Both cloud fixtures were removed. This used the real native commands and backend in an automated harness on one Mac. [Hosted sync steps](../supabase/README.md#verify-cloud-sync)

## Link-only AI acceptance

Google currently documents a Free allowance of up to eight hours of public YouTube video input per day for the preview. Video Tutor reserves time and a conservative input token estimate against the shared request and token ledger. The app-side video cap is eight hours of requested windows per Pacific day. A provider quota response pauses the feature across accounts even if Google's preview counts input differently. [YouTube URL limits](https://aistudio.google.com/docs/video-understanding#youtube)

The hosted `generation` function on the Free development project accepted the clipped-video question with a disposable allowlisted account. Caption Tutor and the authenticated active-draft lookup remained available before, during and after the trial. Removed the disposable identity, its quota row, the temporary helper and the temporary preview allowlist. The feature remains opt-in through the operator's `COUSREDETECTIVE_VIDEO_TUTOR_USERS` setting. See [[Source evidence and video playback#YouTube link analysis without caption upload]].

The operator verified Ask Tutor on the installed Mac app. A second newly created account signed in successfully and saw the preview approval notice. After the operator approved both accounts, confirmed both identities were active and appended the second ID to the existing allowlist. Read-back matched exactly those two IDs, and the unlinked-billing setting remained `true`. Sign out and back in to refresh the client's cached capabilities. [Preview setup](../supabase/README.md#link-only-tutor-preview)

The link-only draft and quiz preview is deployed on the Free test project. One video analysis request and one generation request completed the NASA trial. The first reserves from the video window budget and the second uses the shared generation quota. Video evidence stays local until the learner separately consents to queue a draft. Verified billing remains unlinked, unapproved learners lack the video capability, and both approved accounts are still enrolled. The disposable identity, its cloud rows and the temporary test function were removed.

Before release, verify the intended audience against Google's developer use and age restrictions and its paid-service requirement for API clients made available to users in the EEA, UK or Switzerland. Confirm the right to send each source and disclose the Free-tier data use. A technical pass would support a limited eligible preview. Free-only AI for every user, region and video is outside the verified scope. [Gemini API terms](https://aistudio.google.com/docs/terms#use-restrictions)
