# Cloud generation

The Phase 2 backend saves one generation job per learner and produces one draft lesson from a bounded segment of timestamped captions. It accepts a Supabase user JWT, verifies the user with Auth, and accesses persisted jobs through service-only database functions. The first hosted draft reached **Draft ready** and showed local-save confirmation on macOS. Reopening that draft offline and recovering the hosted job after restart remain pending.

## Desktop workflow

After the backend is deployed and configured, open a desktop chapter with imported captions and expand **Connect a Supabase Free project** in **Cloud lesson draft**. Sign in with the project URL, its publishable key, and an existing account. Confirm permission to send the chapter captions, click **Queue draft**, and then **Generate draft**. **Refresh status** fetches the checkpoint without starting a generation call. A paused job shows its retry time.

The app keeps Auth tokens in native memory. Signing in again restores access to the saved remote job for the same project and account. The local library keeps completed drafts available offline.

## Local verification

```sh
node --max-old-space-size=64 --test 'tests/unit/*.test.*'
deno check supabase/functions/generation/index.ts
bash tests/integration/run-generation-sql.sh
```

The SQL test uses `initdb`, `pg_ctl`, and `psql` to create a disposable local PostgreSQL instance on a private Unix socket. Unit tests replace provider and gateway HTTP responses. These checks require no Supabase or Gemini credentials.

## Job API

Send requests under `/functions/v1/generation/jobs` with the signed-in user's bearer JWT and the project publishable key.

| Request | Behavior |
| --- | --- |
| `POST /jobs` | Save `{ idempotencyKey, input }`. The input includes explicit consent, one source segment and its ordered caption cues. Use a UUID to retry the same creation request. |
| `GET /jobs/:id` | Return the current status, retry time, attempts and validated result for the owner. |
| `POST /jobs/:id/step` | Reserve quota and a short lease, run one provider request, then store the validated result or a retry checkpoint. A provider or local quota pause returns HTTP 429 and a retry time when available. |
| `POST /jobs/:id/cancel` | Cancel an active job and prevent an in-flight response from publishing. |

The successful status is `ready`. The caller can reopen the same job after a restart. Generated sections must cite cue IDs from the submitted segment. Private notes are outside this request contract.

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
