# macOS hosted acceptance for Phases 3 and 4

Use the latest macOS build, a dedicated Supabase Free test project, and a disposable email/password learner. For two-device sync, use two Macs or two macOS user profiles with separate local libraries. Only use test notes in those libraries because enabling sync uploads notes and completion from the entire library.

## 1. Deploy the Free test backend

1. In Supabase, verify the test project is on the Free plan. Copy its public project reference, project URL and publishable key. Create a confirmed email/password user in **Authentication → Users**. Call this **Learner A**. Save its user UUID for the retention test. [Supabase API keys](https://supabase.com/docs/guides/getting-started/api-keys)
2. In Google AI Studio, confirm that billing is unlinked and check the current Free **RPM**, **input TPM** and **RPD** for the app's configured Gemini model. In Supabase **Edge Functions → Secrets**, set `COUSREDETECTIVE_GEMINI_BILLING_UNLINKED` to `true`, store the provider key as `COUSREDETECTIVE_GEMINI_API_KEY`, and set the three numeric limits in `COUSREDETECTIVE_GEMINI_RPM`, `COUSREDETECTIVE_GEMINI_TPM` and `COUSREDETECTIVE_GEMINI_RPD`. Reuse working values if they still match the Free project. [Gemini rate limits](https://aistudio.google.com/docs/rate-limits)
3. From the repo root, run the CLI commands below. Replace `TEST_PROJECT_REF` with the public reference. Inspect the dry run before running `db push`. On a fresh test project, all migrations from this checkout should be listed. If an older project was set up by pasting SQL into the dashboard and the dry run shows its existing schema as unapplied, use a fresh Free test project or reconcile its migration history against the actual schema before applying changes. [Hosted CLI targets](https://supabase.com/docs/guides/local-development/local-and-hosted-projects)

```sh
npx supabase login
npx supabase link --project-ref TEST_PROJECT_REF
npx supabase migration list --remote
npx supabase db push --dry-run --remote
```

```sh
npx supabase db push --remote
npx supabase functions deploy generation --use-api
npx supabase functions deploy account --use-api
npx supabase functions deploy sync --use-api
```

4. Open the latest app bundle. In a managed build, choose **Sign in or create an account** and use Learner A's email and password. In an unconfigured debug build, choose **Connect a Supabase Free project** and supply the test project URL and publishable key as well. Sign in again after a backend update so the app refreshes its generation capabilities. [Managed build instructions](managed-cloud-release.md)

## 2. Phase 3 generation, quizzes and tutor

1. Create a fresh course with the [official Sintel video](https://www.youtube.com/watch?v=eRsGyueVLvQ) and its [English SRT from the Xiph mirror](https://ftp.lysator.liu.se/pub/xiph/media/sintel/subtitles/sintel_en.srt). Use **Enter times** with two adjacent chapters, **1:47–2:14** and **2:14–4:28.500**. Enter `Blender Foundation` as the creator. [Subtitle license](https://ftp.lysator.liu.se/pub/xiph/media/sintel/subtitles/README.txt)
2. Open chapter 1 and expand **Cloud lesson draft → Generate course drafts**. Confirm consent and select **Generate remaining drafts**. If you catch the run in progress, select **Pause after this chapter**, reopen the course and use **Resume course generation**. Expect **2 of 2 chapter drafts ready** and citations within each chapter's bounds.
3. In chapter 1, open **Lesson quiz**, answer every question and select **Check answers**. Open a citation and verify its caption. Open **Lesson tutor**, ask what the traveler is searching for, confirm consent and submit. Expect a caption-backed answer identifying a dragon. If a generated draft contains no quiz, record the result and check the source excerpt and logs before spending more quota. If quota pauses a job, wait until its displayed retry time and resume that same job.
4. Disconnect Wi-Fi, quit and reopen the course. Confirm the draft, score and cited caption text are still visible, and any new tutor request is unavailable. Try **Placement test** on the chapter and confirm it leaves completion status intact. Add a notes bookmark, review a flashcard, and open **Study schedule** to verify the saved plan updates as you complete a chapter.

## 3. Phase 4 sync across two local libraries

Before syncing, create a link-only test course with **Split by duration** and the video's duration. Pick 4, 5 or 7 chapters and change one interior end time before saving. The next chapter should start at that edited boundary. Open **Transcript → Import captions** to attach the authorized SRT later. Automatic lookup needs the optional function and app build setting. [Configure the Free duration lookup](../supabase/README.md#optional-youtube-duration-lookup)

1. On **Library A**, add a note such as `Sync test original` to chapter 1, wait for **Saved on this device**, and select **Mark complete**. Under **Cloud lesson draft → Cloud sync**, confirm consent and choose **Enable sync and upload local changes**. If prompted to continue, select **Sync now** until the queue empties.
2. In that course, choose **Export course → Sync layout**. On **Library B**, select **Library → Import sync layout** and open the saved JSON. Sign in as **Learner A**, explicitly enable sync there, and run until caught up. Verify the same note and chapter completion on Library B. Use **Export course → Markdown** or **JSON** while offline to verify the native save picker and local export.
3. To test conflicts, take both libraries offline before editing the same note. On Library A enter `Sync test edit A`. On Library B enter `Sync test edit B`. Reconnect and sync **Library A first**, then **Library B**, then **Library A again**. Verify both versions are present as separate notes. Repeat with a different note, deleting it on A and editing it offline on B. Sync A, then B, then A again. The deleted record stays removed and B keeps its unsent edit as a separate local note.

## 4. Phase 4 expiry, cleanup and restore

Run these changes only against the disposable learner on the dedicated Free test project. Finish syncing Library A first so it has the local notes and completion you will restore.

1. In the test project's SQL Editor, set Learner A's activity to 25 days ago by replacing `LEARNER_A_UUID` below with the exact Auth user UUID. Expect exactly one returned row. Reopen the course and confirm the cloud inactivity warning. Leave **Keep cloud account active** untouched during the expiry test.

```sql
update public.profiles
set last_active_at = now() - interval '600 hours'
where user_id = 'LEARNER_A_UUID'::uuid
  and deletion_requested_at is null
returning user_id, last_active_at;
```

2. Run the same statement with `interval '720 hours'`. Reopen the course. Expect expired cloud access while its local notes, drafts and progress remain available. If a cleanup run already removed the Auth identity, the old sign-in should fail.
3. The Free test project already has the hourly job enabled. Check **Cron → Runs** after the next UTC hour and verify that Learner A has disappeared from **Authentication → Users**. The SQL below registers the job when setting up a new test project after enabling **Cron** under **Integrations**. [Supabase Cron quickstart](https://supabase.com/docs/guides/cron/quickstart)

```sql
select cron.schedule(
  'cousredetective-account-retention',
  '0 * * * *',
  'select public.run_account_retention(100)'
);
```

4. Create a second confirmed disposable cloud user with a different UUID, **Learner B**. On **Library A**, sign out of the old identity, open the same saved course and sign in as Learner B. **Cloud sync** should ask for consent. Select **Enable sync and upload local changes** only when ready, then sync until caught up.
5. In a clean local library, import the same sync layout, sign in as **Learner B**, enable sync and check that the saved test notes and completion arrive. A fresh macOS user profile gives you a clean library without altering your existing installs. A successful restore preserves the data on Library A and requires that explicit upload to Learner B. For a separate **Delete cloud account** check, use a third disposable identity and confirm that the same worker removes its cloud identity while the local course is still readable.

## 5. Link-only draft and quiz on macOS

The Free test backend is already deployed for the two approved preview accounts. Use the latest managed Apple silicon test build and sign in with one of those accounts. The build supplies the cloud configuration.

1. Quit any open copy of CourseDetective. From the project root, run `open apps/desktop/src-tauri/target/release/bundle/macos/CourseDetective.app`.
2. Reuse the captionless NASA course, or choose **New course** and paste the [NASA launch-poll video URL](https://www.youtube.com/watch?v=KKuYKc4x5xc). Enter `NASA Launch Poll` for the course title and `NASA` for the creator. Choose **Enter times** and name the chapter `Launch poll`. Set its start to `0:05` and end to `0:55`. Leave **Captions** empty and select **Save course**.
3. Open **Launch poll → Cloud study tools**. Sign out and back in if already signed in so the app refreshes preview access. Accept the video analysis consent, select **Analyze video window** and wait for **AI-derived evidence saved for 0:05–0:55**.
4. Accept the separate draft consent, choose **Queue draft**, then choose **Generate draft**. Wait for **Draft ready**. If a Free quota pause appears, use **Resume generation** on that job when the displayed retry time arrives.
5. In the draft, expand an **AI-derived video evidence** entry and select **Replay evidence**. Compare the weather chance near `0:09` and the mission manager's go near `0:47` when the generated draft cites those lines. Gemini can choose different evidence and questions between runs.
6. Open **Lesson quiz**, answer every question and select **Check answers**. Confirm a score and explanations appear. Turn off Wi-Fi, quit and reopen the app, then open the chapter again. Confirm the draft and last score are still visible. Select **Try again**, answer the quiz and check the new score offline.

### Link-only placement

1. Open the latest test build with Wi-Fi off. Reopen the existing NASA course with its saved quiz.
2. In **Course outline**, expand **Placement test**, choose **Launch poll**, and select **Start placement test**. Answer all questions and select **Save result**. A perfect score shows **Mastered**. A lower score shows **Review recommended**.
3. Select **Done**, then quit and reopen the app. Verify the score and **Retake placement test** are available offline. Check that the chapter's completion status and its last **Lesson quiz** score are still the same.

## 6. Offline export and sync-layout file pickers

1. With Wi-Fi off, open the saved NASA course. Choose **Export course → Markdown** and cancel once. Open it again and save to a new filename. Export **JSON** and **Sync layout** to two different filenames in the same folder.
2. Open the Markdown in Obsidian or a text editor. Verify that it lists the chapter and its timestamps. Verify that the course JSON contains the chapter and any saved study material. The sync layout JSON should contain the chapter title and its start and end time, along with the stable course and chapter IDs.
3. Go to **Library → Import sync layout**. Cancel once and confirm the library stays open. Open it again and select the sync layout JSON. The app should reopen the same course with the same chapter timing and existing progress, and the library should still contain one copy of the course. This confirms the local file picker and repeated import. The separate two-library checklist covers cloud sync and restore.

## Record the outcome

Record each result as **Pass**, **Fail**, or **Pending** for two-chapter generation, quiz, tutor, offline reopen, export, two-device sync, note conflict, tombstone, expiry warning, expiry block, scheduled cleanup and restore. For the NASA preview, record analysis, draft, replay, offline quiz and offline placement separately. Include the app build and any displayed error message or retry time. Keep passwords and API keys out of screenshots and logs.
