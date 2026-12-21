# Managed cloud release

In a managed build, learners can create a course and work locally as soon as the app opens. To generate drafts, use the tutor or enable sync, they sign in with an email and password. The app connects to the packaged project. **Create account** sends a confirmation email and the learner signs in after confirming.

## Configure the app's hosted project

1. The release maintainer selects the app's Supabase Free project and sets the server-only Gemini credentials and measured Free quotas. Free billing eligibility, generation and retention checks are covered by the hosted acceptance guide. [Hosted acceptance](macos-phase-3-4-acceptance.md)
2. Apply the active-draft recovery migration `20261218000100_active_generation_recovery.sql` and deploy the current `generation` Edge Function to the managed project. Apply the earlier project migrations and deploy `account` and `sync` as documented. Keep JWT checks enabled for these three functions.
3. Configure Supabase Auth email confirmation with a working Site URL and an operator-managed sender on a suitable free tier. Supabase's built-in mail is for project team addresses. An external learner must be able to receive the email and confirm their account before public distribution. The maintainer can use an already-confirmed account for a limited demo. [Supabase email delivery](https://supabase.com/docs/guides/auth/auth-smtp)
4. Set `COUSREDETECTIVE_SUPABASE_PROJECT_REF` and `COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY` in the build environment. Only the public project reference and `sb_publishable_` key belong in the app. The Gemini key, database credentials and Supabase secret keys stay on the server. The packaged project is fixed in a managed build and also supplies automatic YouTube duration when the metadata function is configured. [Supabase API keys](https://supabase.com/docs/guides/getting-started/api-keys) · [Duration setup](../supabase/README.md#optional-youtube-duration-lookup)

### Verify public signup email

1. Select **Brevo Free**, which includes up to 300 email sends per day. In **Settings → Senders, Domains, IPs → Senders**, add `CourseDetective` and an address you control, then verify it. Authenticate a domain you already control for a stable sender address. For a trial with a verified Gmail address, Brevo can substitute a provider-managed From address. Verify actual delivery before relying on that option. [Brevo Free](https://help.brevo.com/hc/en-us/articles/208589409-About-Brevo-s-pricing-plans) · [Sender setup](https://help.brevo.com/hc/en-us/articles/208836149-Create-a-new-sender-From-name-and-From-email) · [From address rewriting](https://help.brevo.com/hc/en-us/articles/14925263522578-Comply-with-Gmail-Yahoo-and-Microsoft-s-requirements-for-email-senders)
2. In Brevo **Settings → SMTP & API → SMTP**, copy the SMTP login and generate a dedicated SMTP key. In the existing Supabase Free project, open **Authentication → Emails → SMTP Settings** and enable custom SMTP. Enter `CourseDetective` as the sender name, the verified sender address as the sender email, `smtp-relay.brevo.com` as the host, `587` as the port, the Brevo SMTP login as the username and the SMTP key as the password. Save the password in Supabase Auth settings. Disable link tracking for Auth emails if enabled so the provider leaves the confirmation link intact. [Brevo SMTP setup](https://help.brevo.com/hc/en-us/articles/7924908994450-Send-transactional-emails-using-Brevo-SMTP) · [Supabase custom SMTP](https://supabase.com/docs/guides/auth/auth-smtp) · [Auth link tracking](https://supabase.com/docs/guides/deployment/going-into-prod)
3. Keep **Confirm email** enabled. In **Authentication → URL Configuration**, set **Site URL** to a working HTTPS page you control that tells learners to return to CourseDetective. A static GitHub Pages page from a public repository can serve this purpose on GitHub Free. The app uses a separate email and password sign-in after browser confirmation. [Supabase redirect URLs](https://supabase.com/docs/guides/auth/redirect-urls) · [GitHub Pages quickstart](https://docs.github.com/en/pages/quickstart)
4. From the managed app, send one signup confirmation to an authorized disposable inbox outside the project team. Verify receipt, open the confirmation link, then return to the app and sign in using that account. Record delivery and sign-in separately and clean up the disposable account. The existing macOS and Windows app bundles use the new mail settings through the same hosted project.

## Build and accept

The current macOS release targets Apple silicon. Run this from `apps/desktop` on an Apple silicon Mac after installing the locked dependencies and setting the two public build values.

```sh
COUSREDETECTIVE_REQUIRE_MANAGED_CLOUD=1 npm run build -- --bundles app -- --locked
```

The app bundle is under `src-tauri/target/release/bundle/macos/`. For a universal macOS package, install the `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets and add `--target universal-apple-darwin` to the Tauri build arguments. The universal bundle is under `src-tauri/target/universal-apple-darwin/release/bundle/macos/`. Windows uses `verify-windows.ps1 -FinalProduct -NoLaunch` with the same build values. The explicit release paths fail if managed configuration is missing. [Shared installed-app checklist](installed-app-acceptance.md)

The release artifact is `CourseDetective.app`. It uses the existing application identifier and managed Supabase project so previous local libraries and cloud accounts remain accessible under the new name.

Optimized builds fail if the public project reference or publishable key is missing. Learners install the app and either work locally or create an account and confirm their email. The two public build values are packaged into the app. The maintainer supplies them once during packaging.

Use a clean app library to create a local course and open **Sign in or create an account**. Confirm email delivery to a disposable external address, finish signup, and sign in using the same email. Generate a short authorized-caption draft. Verify the quota pause behavior and that the local course opens offline. For draft recovery, leave a draft queued in one course and try to generate another. Open the earlier chapter from the recovery card or confirm cancellation. Retry the new course. Follow the full hosted acceptance checklist before distributing the build. [Phase 3 and 4 acceptance](macos-phase-3-4-acceptance.md)

## Approve a learner for Free cloud AI

Email confirmation enables managed sign-in and optional sync. Cloud AI has a separate account approval so the maintainer can verify eligibility and manage the shared Free quota. Use the preview for eligible adults using the app for professional or business purposes in supported regions. Google's terms require Paid Services for API clients offered to users in the EEA, Switzerland and the United Kingdom. [Gemini use restrictions](https://aistudio.google.com/docs/terms#use-restrictions)

1. Have the learner create an account and open their confirmation email. In **Authentication → Users**, find the email, check that it is confirmed and copy its Auth user ID.
2. In **Edge Functions → Secrets**, set `COUSREDETECTIVE_AI_APPROVED_USERS` to the complete comma-separated list of approved IDs, including the existing testers you want to retain. When this setting is absent, the function uses the existing `COUSREDETECTIVE_VIDEO_TUTOR_USERS` list. An explicitly empty new list grants no AI access. Store user IDs in Supabase and keep email addresses out of release artifacts.
3. Have the learner sign out and back in so the app refreshes the available features. Removing an ID stops new AI requests for that account. Local learning, saved drafts, and sync have their own lifecycle.

## Prepare the download page

Publish only artifacts that passed the acceptance checks for the same version. Keep the macOS Apple silicon ZIP and Windows x64 NSIS installer together with their SHA-256 checksums. Build the Windows `0.1.1` artifact using `verify-windows.ps1 -FinalProduct -NoLaunch`, then test the installed build following the shared checklist. The Windows `0.1.0` result establishes the prior candidate. [Installed-app acceptance](installed-app-acceptance.md)

For a controlled preview, use a GitHub release visible to the approved testers or a restricted file share. Use a draft in **Releases → Draft a new release**, choose a version tag matching the source, mark the release as a prerelease, attach both verified installers and their checksums, then publish when the distribution scope is approved. Recipients download the artifact for their platform, open CourseDetective, and can use the installed app with their email and password. [GitHub release steps](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)

Describe the current signing status on the download page. The Apple silicon preview is ad-hoc signed and lacks Apple notarization. The Windows NSIS preview is unsigned. Gatekeeper, SmartScreen or Windows Smart App Control may block a download. Trusted public macOS distribution requires an eligible Developer ID and notarization. [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) · [Windows signing](https://v2.tauri.app/distribute/sign/windows/)

Deploy the matching `source-metadata` Edge Function before sharing `0.1.1`. It checks YouTube's Made for Kids and embeddable flags and returns the decision in a response header so older clients can still read duration. Check that the NASA clip plays in-app and that a blocked or unknown embed can be opened in the browser. The app collects privacy and terms acceptance before mounting study features and keeps the policy accessible from the sidebar. Review and verify a desktop update path before an unrestricted public release. Keep Gemini distribution within the eligibility rules above and the project's Free limits. [YouTube developer policies](https://developers.google.com/youtube/terms/developer-policies)
