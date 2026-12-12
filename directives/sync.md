# Sync

Accept authenticated requests with matching current generation epoch. Check expiry and storage budget before operating. Apply outbox mutations atomically by mutation UUID and base version. Acknowledge after commit and return paged deltas with cursors.

Merge completion monotonically except for explicit resets. Preserve a note conflict as a separate copy. Tombstones win over stale edits. Local material stays readable if the project is offline or an account expires. Re-upload after expiry requires explicit restore consent and a new cloud identity.

Exercise two-learner isolation, duplicates, conflicts, deletion order, interrupted reconnects and rejection of late writes.
