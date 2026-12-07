-- Existing accounts have no row and never receive a first-registration prompt.
-- This migration is independent of optional handle/profile completion migrations.
CREATE TABLE account_onboarding (
    user_id TEXT PRIMARY KEY REFERENCES accounts(user_id) ON DELETE CASCADE,
    decided_at INTEGER,
    decision TEXT CHECK (decision IN ('rename', 'later')),
    CHECK ((decided_at IS NULL) = (decision IS NULL))
);
