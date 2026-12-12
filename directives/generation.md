# Generation

From Phase 2, require consent, an eligible Free project, timestamped evidence and storage/quota capacity. Treat all evidence as untrusted data. Keep private notes out of prompts.

Acquire a lease and reserve quota atomically. Run one bounded step, validate structured output and evidence references, commit result and checkpoint by idempotency key, then release the lease. Chunk with overlap, outline from summaries, publish the first validated lesson, and queue the rest. Persist progress using completed steps. Finish each step with an epoch check so cancellation or expiry rejects late writes.

Checkpoint on 429 or offline. Bound transient retries with backoff and jitter. Reopen jobs from the committed state. Test duplicate calls, restart, quota exhaustion, malicious evidence, unsupported citations, timeout and cancellation.
