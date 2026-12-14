-- Existing idempotency keys always refer to the original request shape.
ALTER TABLE generation_checkpoints ADD COLUMN include_context INTEGER NOT NULL DEFAULT 0
    CHECK (include_context IN (0, 1));
