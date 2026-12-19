# Managed cloud release

In a managed build, learners can create a course and work locally as soon as the app opens. To generate drafts, use the tutor or enable sync, they sign in with an email and password. The app connects to the packaged project. **Create account** sends a confirmation email and the learner signs in after confirming.

## Configure the app's hosted project

1. The release maintainer selects the app's Supabase Free project and sets the server-only Gemini credentials and measured Free quotas. Free billing eligibility, generation and retention checks are covered by the hosted acceptance guide. [Hosted acceptance](macos-phase-3-4-acceptance.md)
2. Apply the active-draft recovery migration `20261218000100_active_generation_recovery.sql` and deploy the current `generation` Edge Function to the managed project. Apply the earlier project migrations and deploy `account` and `sync` as documented. Keep JWT checks enabled for these three functions.
3. Configure Supabase Auth email confirmation with a working Site URL and an operator-managed sender on a suitable free tier. Supabase's built-in mail is for project team addresses. An external learner must be able to receive the email and confirm their account before public distribution. The maintainer can use an already-confirmed account for a limited demo. [Supabase email delivery](https://supabase.com/docs/guides/auth/auth-smtp)
4. Set `COUSREDETECTIVE_SUPABASE_PROJECT_REF` and `COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY` in the build environment. Only the public project reference and `sb_publishable_` key belong in the app. The Gemini key, database credentials and Supabase secret keys stay on the server. The packaged project is fixed in a managed build and also supplies automatic YouTube duration when the metadata function is configured. [Supabase API keys](https://supabase.com/docs/guides/getting-started/api-keys) · [Duration setup](../supabase/README.md#optional-youtube-duration-lookup)

## Build and accept

On macOS, run this from `apps/desktop` after installing the locked dependencies and setting the two public build values.

```sh
COUSREDETECTIVE_REQUIRE_MANAGED_CLOUD=1 npm run build -- --bundles app -- --locked
```

The app bundle is under `src-tauri/target/release/bundle/macos/`. For a universal macOS package, install the `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets and add `--target universal-apple-darwin` to the Tauri build arguments. Windows uses `verify-windows.ps1 -FinalProduct -NoLaunch` with the same build values. The explicit release paths fail if managed configuration is missing. [Shared installed-app checklist](installed-app-acceptance.md)

Use a clean app library to create a local course and open **Sign in or create an account**. Confirm email delivery to a disposable external address, finish signup, and sign in using the same email. Generate a short authorized-caption draft. Verify the quota pause behavior and that the local course opens offline. For draft recovery, leave a draft queued in one course and try to generate another. Open the earlier chapter from the recovery card or confirm cancellation. Retry the new course. Follow the full hosted acceptance checklist before distributing the build. [Phase 3 and 4 acceptance](macos-phase-3-4-acceptance.md)
