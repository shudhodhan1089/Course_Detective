# Phase 0 evidence and open checks

Updated December 12, 2026.

| Verification | Result |
| --- | --- |
| Transcript import | Five tests passed for transcript ingestion, including an empty-caption regression and 360,000 cues over a synthetic 100-hour input. The importer read 26 creator-published Sintel cues and 49 nonempty cues from NASA's official SRT. |
| macOS native playback | The WKWebView probe confirmed playback at 15.21 seconds after a 15-second seek and paused at 25.05 seconds against a 25-second target. |
| Windows native playback | The Windows operator reported `SEGMENT_PASS`. Screenshots show Windows build 10.0.26300 and WebView2 159.0.4402.55. The prior .NET 8 build emitted an MSB3277 WindowsBase warning. The probe now targets .NET 10 and excludes the unused WPF wrapper. A fresh Windows build and run remain open. |
| Creator-provided captions | The Blender Foundation's official Sintel upload streamed in WKWebView. The 129 s test overlapped a creator caption starting at 129.400 s. Playback advanced at 129.19 s and paused at 139.07 s. Spoken text alignment was unmeasured. |
| Playback alternatives | The macOS app-scoped offline simulation kept playback disabled and exposed the canonical timestamped fallback link. Browser launch, creator-disabled embed handling and Windows offline behavior remain open. |
| Free cloud | Live Supabase Auth passed. The operator's terminal showed successful sign-in, user verification, anonymous denial and test-session sign-out. The operator also supplied a passing terminal result for structured output from `gemini-3.5-flash-lite` and a screenshot confirming the project's model limits. See [[Free cloud and account retention]] for the current hosted draft check. |

The related test procedures are in the [Phase 0 runbook](../directives/phase-0.md). See [[Source evidence and video playback]] and [[Free cloud and account retention]].
