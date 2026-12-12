# Phase 0 feasibility

**Inputs.** A machine with Xcode and WKWebView, Windows with .NET 10 SDK and the Edge WebView2 Runtime, Node 24+, an appropriately licensed caption sample, embeddable and creator-blocked test videos, and operator access to verified free cloud projects. Keep test credentials out of the repo and recordings.

## Source

Run `node --max-old-space-size=64 --test tests/unit/transcript.test.mjs`. Compare SRT and WebVTT fixtures against known cues and check duration validation and incremental input. Use user-provided, rights-cleared SRT/VTT as the supported evidence path. A creator can export a subtitle file from YouTube Studio. Associate a real imported track with a video only after checking attribution and offsets against the creator's original. Use manual chapters if evidence is unavailable. [YouTube Studio export](https://support.google.com/youtube/answer/2734705?hl=en)

For a reproducible real source, use the Blender Foundation's official Sintel upload (`eRsGyueVLvQ`) and creator-published English SRT. Store the downloaded caption text under `.tmp/phase0/` and preserve the creator attribution. The 26-cue track contains a cue starting at 129.400 s. [Creator release](https://durian.blender.org/wp-content/content/download.html) · [Official upload](https://www.youtube.com/watch?v=eRsGyueVLvQ) · [English SRT](https://media.xiph.org/sintel/subtitles/sintel_en.srt) · [Subtitle license](https://media.xiph.org/sintel/subtitles/README.txt)

## Playback

- macOS: run `sh execution/phase0/run-macos-player.sh [VIDEO_ID]` from an interactive terminal with network access. Use `--build-only` to verify compilation. `--automatic` runs the muted seek/pause test without a click when the app window is visible.
- Add `--start-at=129` for the Sintel caption interval. The ten-second test segment ends at 139 s. Run `sh execution/phase0/run-macos-player.sh --simulate-offline` for an app-scoped network block. Expect `OFFLINE_PASS` with playback disabled and the timestamped fallback link available.
- On Windows, follow [Windows setup and playback test](../README.md#windows-setup-and-playback-test). Add `-VideoId VIDEO_ID` to the setup command to test a specific video. The probe uses an app-owned virtual HTTPS origin. Inspect the outgoing embed Referer during evaluation. If identity fails, test the documented request header configuration or an app-owned HTTPS origin within free hosting.
- The default video is YouTube's IFrame docs example. Start the segment at 15 s and confirm time advances within 2 s of the target. Verify that the player actually transitions to paused around 25 s. Confirm the browser link opens the canonical timestamped watch URL. Repeat with a creator-controlled disabled embed and an offline network. Record the OS, WebView/runtime, identity mechanism, event log and timing. Treat player readiness alone as partial evidence.
- Use the installed app identity when testing a distribution candidate. Preserve the YouTube viewport, branding, controls and ad behavior. Record embed refusal (101/150) separately from missing client identity (153) and network failures. [IFrame API](https://developers.google.com/youtube/iframe_api_reference) · [YouTube embed requirements](https://developers.google.com/youtube/terms/required-minimum-functionality)

## Free cloud

Verify in each provider console that the project is Free, Gemini billing is unlinked, and the operator and planned audience qualify under the current terms. Record actual region, model, request and token quotas, day boundary, and auth mode. Supabase must support the project's Auth, Edge and Postgres operations using Free. Record authenticated connectivity with an isolated test identity. Testing an actual deployed expiry schedule belongs to Phase 4.

### Supabase Auth

Use a Supabase Free project with a dedicated, confirmed test user that can sign in by email and password. Locate the project reference in the dashboard and use its publishable key. Enter the following in the macOS terminal from the project root. The probe tests anonymous denial and authenticated user retrieval, then signs out the test session. The flag records the operator's Free plan check. [Supabase API keys](https://supabase.com/docs/guides/getting-started/api-keys)

```zsh
read -r 'COUSREDETECTIVE_SUPABASE_REF?Supabase project reference: '
read -r 'COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY?Supabase publishable key: '
read -r 'COUSREDETECTIVE_SUPABASE_TEST_EMAIL?Test user email: '
read -rs 'COUSREDETECTIVE_SUPABASE_TEST_PASSWORD?Test user password: '
export COUSREDETECTIVE_SUPABASE_REF COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY
export COUSREDETECTIVE_SUPABASE_TEST_EMAIL COUSREDETECTIVE_SUPABASE_TEST_PASSWORD
node execution/phase0/check-supabase.mjs --free-project
unset COUSREDETECTIVE_SUPABASE_REF COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY
unset COUSREDETECTIVE_SUPABASE_TEST_EMAIL COUSREDETECTIVE_SUPABASE_TEST_PASSWORD
```

### Gemini inference

For one synthetic Gemini request, pass a key through the process variable `COUSREDETECTIVE_GEMINI_SMOKE_KEY` and run `node execution/phase0/check-gemini.mjs --billing-unlinked` only after verifying the console. Clear the process variable afterward. The flag records operator attestation. A successful API response cannot certify the account's billing state. Keep the key out of files, shell command arguments and recorded output. A provider 429 leaves the live check pending and must never trigger a paid retry.

## Gate output

Record each check as passed, failed, or blocked in [DECISIONS.md](../docs/DECISIONS.md). Advance to Phase 1 only after lawful evidence acquisition, live free access and segment playback on both native engines have evidence. Record any unsupported sources or zero-cost constraints in the same log.
