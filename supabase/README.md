# Cloud generation

The backend saves generation jobs and produces draft lessons from bounded segments of timestamped captions. It accepts a Supabase user JWT, verifies the user with Auth, and accesses persisted jobs through service-only database functions. The first hosted draft reached **Draft ready**, reopened offline on macOS and recovered after reconnecting.

## Desktop workflow

After the backend is deployed and configured, open a desktop chapter with imported captions and expand **Connect a Supabase Free project** in **Cloud lesson draft**. Sign in with the project URL, its publishable key, and an existing account. Confirm permission to send the chapter captions, click **Queue draft**, and then **Generate draft**. **Refresh status** fetches the checkpoint without starting a generation call. A paused job shows its retry time.

The app keeps Auth tokens in native memory. Signing in again restores access to the saved remote job for the same project and account. The local library keeps completed drafts available offline.

The connection form is for an unconfigured development build. A managed release shows a learner account form with email and password and connects to the project configured by the maintainer. [Managed release](../docs/managed-cloud-release.md)

## Local verification

```sh
node --max-old-space-size=64 --test 'tests/unit/*.test.*'
deno check supabase/functions/generation/index.ts
bash tests/integration/run-generation-sql.sh
```

The SQL test uses `initdb`, `pg_ctl`, and `psql` to create a disposable local PostgreSQL instance on a private Unix socket. Unit tests replace provider and gateway HTTP responses. These checks require no Supabase or Gemini credentials.

## Optional YouTube duration lookup

The automatic splitter accepts a user-entered duration in any build. To enable automatic lookup in a distribution build, configure a dedicated no-billing Google Cloud project for YouTube Data API v3 and restrict the project's API key to that API. Set the key as `COUSREDETECTIVE_YOUTUBE_API_KEY` in Supabase Edge Function secrets and deploy `source-metadata` on the linked Free test project. Keep the Google key in server secrets. The public endpoint accepts one validated video ID and the app receives no server credentials. Enable runtime monitoring before distributing the endpoint publicly. [YouTube videos.list](https://developers.google.com/youtube/data/reference/rest/v3/videos/list) · [YouTube API quota](https://developers.google.com/youtube/data/determine_quota_cost)

```sh
npx supabase functions deploy source-metadata --use-api
```

Managed builds use their packaged Supabase project for duration lookup. `COUSREDETECTIVE_METADATA_PROJECT_REF` is available only as a fallback for builds with no managed project. To verify, paste a public recorded YouTube link in **New course → Split by duration** and compare the filled duration with YouTube. Disconnect and verify manual entry still works. The endpoint reads title, creator, and duration, and the app saves the learner's course fields and approved chapter timestamps. It also checks YouTube's Made for Kids and embeddable fields. The desktop embeds a video only when both fields permit it, and otherwise directs the learner to **Open YouTube**.

## Job API

Send requests under `/functions/v1/generation/jobs` with the signed-in user's bearer JWT and the project publishable key.

| Request | Behavior |
| --- | --- |
| `GET /functions/v1/generation/capabilities` | Reports chapter context, quiz and eligible tutor support. Requires an authenticated user and uses no Gemini quota. |
| `POST /jobs` | Save `{ idempotencyKey, input }`. The input includes explicit consent, one source segment and its ordered caption cues. Use a UUID to retry the same creation request. |
| `GET /jobs/:id` | Return the current status, retry time, attempts and validated result for the owner. |
| `GET /jobs/active` | Return the learner's queued, running or quota-paused draft, if any, without sending its captions or result. |
| `POST /jobs/:id/step` | Reserve quota and a short lease, run one provider request, then store the validated result or a retry checkpoint. A provider or local quota pause returns HTTP 429 and a retry time when available. |
| `POST /jobs/:id/cancel` | Cancel an active job and prevent an in-flight response from publishing. |

The successful status is `ready`. The caller can reopen the same job after a restart. Generated sections must cite cue IDs from the submitted segment. Private notes are outside this request contract.

If a different active draft blocks a new draft, the app looks up the active job and can open its chapter when the local checkpoint is available. A learner can also confirm cancellation. A conflict with no active job can indicate a saved request mismatch. Refresh its status before trying again.

### Verify course generation with neighboring context

Use the updated `generation` Edge Function on the linked Supabase Free test project. The desktop discovers support on its signed-in session. New course-run jobs can include up to three cues from the 30 seconds on either side of a chapter when the neighboring chapter touches it. The context has a 3 KiB budget inside the existing 48 KiB input limit and is included in the provider quota estimate. It supplies continuity, and citation validation uses the chapter's own cues. Older hosted functions continue to accept the legacy input. Existing checkpoints keep the format chosen when they were created.

[Test project deployment](#deploy-on-a-supabase-free-test-project)

Use a new two-chapter test course after deploying so it creates fresh checkpoints. The authorized Sintel captions used for the earlier test contain cues in both **2:09–2:14** and **2:14–2:23**. Import that caption track, enter the two contiguous chapter ranges, then sign in and choose **Cloud lesson draft → Generate course drafts**. Confirm the course consent, run until **2 of 2 chapter drafts ready**, and open each draft's citation to verify its timestamp remains within that chapter. Reopen the course to confirm the outline still shows both saved chapters.

### Verify a generated quiz

Deploy the current test backend and sign in again to refresh its capabilities. Create a fresh draft for a chapter with several informative captions. The Sintel excerpt from **2:01–2:36** is a candidate with more dialogue than the earlier short probe. The draft request includes quiz generation in the same Gemini call. Sparse evidence can produce a draft without a quiz.

Open **Lesson quiz**, answer every question and choose **Check answers**. Open a cited timestamp and confirm the caption comes from the tested chapter. Quit and reopen offline to verify the score and explanation persist. Select **Try again** to check a new attempt locally.

### Verify the lesson tutor

Sign in and open **Cloud lesson draft → Lesson tutor** on a chapter with authorized captions. Ask a specific question using words from the captions, confirm consent and submit. Open a citation and check its text and timestamp against the selected chapter. Disconnect and confirm the tutor blocks new submissions. Tutor and draft calls share the project's RPM, input TPM, RPD and two concurrent provider slots. Tutor requests are additionally limited to ten per user per Pacific day. No tutor questions or replies are saved by the app or its database. [Gemini rate limits](https://aistudio.google.com/docs/rate-limits)

### Link-only tutor preview

Apply the video tutor quota migration and deploy the generation function to an eligible Free test project. Keep Gemini billing unlinked. Set `COUSREDETECTIVE_AI_APPROVED_EMAILS` in Edge Function secrets to the comma-separated email roster for eligible learners. With Supabase email confirmation enabled, rostered users gain access when they confirm their address and sign in. Manual UUID approval is also supported through `COUSREDETECTIVE_AI_APPROVED_USERS`, with `COUSREDETECTIVE_VIDEO_TUTOR_USERS` as the fallback. [Email approval procedure](../docs/managed-cloud-release.md#approve-a-learner-for-free-cloud-ai)

Import a public YouTube course without a caption file. Open its tutor and ask a chapter-specific question. For a long chapter, choose the starting point of the video window. After giving consent, submit and replay a timestamp labeled as AI-derived. Test an unsupported question and an unavailable video, and verify that the course still opens offline. [Gemini public YouTube input](https://aistudio.google.com/docs/video-understanding#youtube)

Gemini receives the public YouTube URL, the question and the bounds of a processing window of up to two minutes. Reservations charge the shared request and token ledger before the provider call, with an additional project cap of eight hours of requested video windows per Pacific day. If Gemini reaches its own limits sooner, its quota response pauses the video tutor across the project. Keep imported-caption tutoring available for courses with an authorized track. Each video answer is transient, and the app stores no video or audio file.

### Link-only lesson and quiz preview

The Free implementation uses the same account approval as Ask Tutor for the `videoEvidenceV1` capability. On a link-only chapter, **Analyze video window** sends one consented excerpt of up to two minutes and saves its timestamped observations locally. After separate consent, **Queue draft** and **Generate draft** use the resumable generation workflow. The generated draft may include a quiz when the evidence supports three or more questions. The preview keeps one analyzed window per chapter so saved references remain stable.

The Free NASA smoke test returned a draft with eight citations and three source-checked quiz questions. The live output reopened in the native library and graded offline. Approved testers can run the [installed macOS checklist](../docs/macos-phase-3-4-acceptance.md#5-link-only-draft-and-quiz-on-macos) with their existing account.

### Long chapters within an existing course

In the desktop cloud panel, confirm consent and choose **Generate chapter draft and quiz**. Long or dense captioned chapters use the caption planner’s time and byte budgets. Long link-only chapters use consecutive windows of up to two minutes. The app preserves the original chapter and records each segment and its validated result in SQLite. It runs the next segment while the learner keeps generation open. Pause manually, or use **Resume chapter generation** after a quota or provider pause. A paused run is scoped to the original cloud account and evidence type. Existing legacy drafts remain available through the original workflow.

When the segments finish, the app shows an overview drawn from the generated segment summaries, study sections with replay timestamps, and up to five evidence-linked quiz questions when the material supports them. The app reports segments that yielded no usable evidence. When the backend advertises `chunkResultAckV1`, the desktop acknowledges each chunk after its validated result is saved locally. The server releases the input and result storage and keeps a compact marker to prevent duplicate generation.

Apply migrations `20261221000100_video_evidence_quota.sql` and `20261221000200_acknowledge_chunk_results.sql` before deploying the updated `generation` function. The Free app allows up to 90 video evidence windows per eligible account per Pacific day and shares project RPM, TPM, RPD, concurrency and eight hours of requested video windows per day. Ask Tutor retains its separate limit of ten requests. A ten-hour link-only chapter plans 300 two-minute windows and takes at least four Pacific quota days at the per-account limit. Provider throttling and source availability can extend or block the run. [Gemini video inputs](https://aistudio.google.com/docs/video-understanding#youtube)

## Deploy on a Supabase Free test project

Use a dedicated linked Free test project with disposable test users and verified unlinked Gemini billing. Preview the migration list and confirm the target before applying it. The migrations add account retention, shared tutor quota reservations, and note and completion sync. [Supabase CLI target selection](https://supabase.com/docs/guides/local-development/local-and-hosted-projects)

```sh
npx supabase db push --dry-run --remote
npx supabase db push --remote
npx supabase functions deploy generation --use-api
npx supabase functions deploy account --use-api
npx supabase functions deploy sync --use-api
```

### Verify account retention

The account function reads activity without extending it. **Keep cloud account active** explicitly renews the deadline for an account still active. At 30 days, cloud operations are denied as soon as the server handles a request. An hourly database job removes expired or deletion-requested accounts. Only enrolled app accounts are included. The worker cannot run during a Supabase project pause. The Free test project already has the hourly job enabled at the top of each UTC hour. On a new project, enable `pg_cron` and check **Cron → Jobs** before registering the job below. Check **Cron → Runs** for execution history. [Supabase Cron quickstart](https://supabase.com/docs/guides/cron/quickstart)

```sql
select cron.schedule(
  'cousredetective-account-retention',
  '0 * * * *',
  'select public.run_account_retention(100)'
);
```

The hosted Free test verified the 25-day warning and 30-day access cutoff. A guarded disposable-account run through Cron removed the Auth identity and private rows. Sign-in and the pre-expiry token were rejected after deletion. The separate installed-app check uses **Delete cloud account** on a disposable identity to confirm the app signs out and its saved course remains readable offline. [macOS acceptance checklist](../docs/macos-phase-3-4-acceptance.md#4-phase-4-expiry-cleanup-and-restore)

### Verify cloud sync

Apply the sync records migration on the Free test project before deploying the function. Use a disposable account. Sign in to the first local library, add a test note and mark a chapter complete, then explicitly enable **Cloud sync**. Export a **Sync layout** and import it into a second installation with the same account. Run sync there and confirm that the chapter has the note and its saved completion.

While both installations are offline, edit the same note on both and reconnect them in order. Run sync on each and verify that both edits remain as separate notes. Repeat with a note deleted on one device and edited offline on the other. Confirm that the removed note ID stays deleted. For account recovery, sign in to a new disposable identity after the first is purged and enable sync explicitly from the device that still has the local material.

The Free test project passed the hosted sync and restore trial with two isolated desktop libraries and disposable accounts. A clean receiver under the replacement account received notes and completion after explicit upload from the retained library. See the [macOS acceptance checklist](../docs/macos-phase-3-4-acceptance.md#3-phase-4-sync-across-two-local-libraries) for the installed-app workflow.

## Enable live generation

Use an eligible Free Gemini project and enter the measured limits for `gemini-3.5-flash-lite`. The server activates generation when all settings below are available. Store the provider key in the Edge Function's secret store. The Supabase runtime supplies its own project URL and keys. [Supabase Edge Function secrets](https://supabase.com/docs/guides/functions/secrets)

| Setting | Value |
| --- | --- |
| `COUSREDETECTIVE_GEMINI_BILLING_UNLINKED` | `true` after verifying the actual project |
| `COUSREDETECTIVE_GEMINI_API_KEY` | Server-side Gemini key |
| `COUSREDETECTIVE_GEMINI_RPM` | Requests per minute |
| `COUSREDETECTIVE_GEMINI_TPM` | Input tokens per minute |
| `COUSREDETECTIVE_GEMINI_RPD` | Requests per day |

If **Generate draft** says “Cloud generation is disabled for this project,” check all five names and values under **Edge Functions → Secrets** in the same Supabase project shown in the app. The billing value must be exactly `true` after you confirm billing is unlinked, and quota values must be positive integers written as digits only. The job stays queued and this error occurs before any Gemini request. Save the corrected values and retry **Generate draft** on the existing job. [Supabase Edge Function secrets](https://supabase.com/docs/guides/functions/secrets)

If the generation step returns `502 PROVIDER_UNAVAILABLE`, open **Edge Functions → generation → Logs** and find the `gemini_generation_error` event for that attempt. It records the failure stage, Gemini HTTP status when available, and recognized Google error codes. It excludes keys, caption text and Google’s error message. Deploy the current `generation` function if the failure predates this logging, then resume the queued job once after its retry time. [Supabase Edge Function logs](https://supabase.com/docs/guides/functions/logging)

If the event says `httpStatus: 401` and `googleStatus: UNAUTHENTICATED`, Gemini rejected the credential sent by the Edge Function. In Google AI Studio, create a new Authorization key in the same Free project with billing unlinked. Use the [Phase 0 smoke test](../directives/phase-0.md#gemini-inference) to verify the key, then save that exact key as `COUSREDETECTIVE_GEMINI_API_KEY` in **Edge Functions → Secrets**. Supabase applies the update without a function redeploy. Resume the queued draft, or queue a new draft if the previous job is marked **Generation failed**. [Gemini API keys](https://aistudio.google.com/docs/api-key) · [Supabase Edge Function secrets](https://supabase.com/docs/guides/functions/secrets)

For hosted acceptance, create a job from a short authorized transcript segment, store its generated lesson, and confirm status and result after reconnecting. Test retries and quota exhaustion locally with simulated responses before using live quota.
