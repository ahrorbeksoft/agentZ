-- Cloud Relay credentials (the user's decision of December 16, 2026): linking gives a machine's
-- server a relay credential of its own, kept here as its SHA-256 (base64url), which works only
-- on that machine's relay endpoints and is independent of the account's sign-ins. NULL for a
-- machine linked before, until its server swaps the session it holds for one.
ALTER TABLE relay_tunnels ADD COLUMN machine_token_hash TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_relay_tunnels_machine_token ON relay_tunnels(machine_token_hash);
