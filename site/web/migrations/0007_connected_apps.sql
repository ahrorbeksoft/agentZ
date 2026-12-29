-- Connected apps: Claude Code, Codex, claude.ai, ChatGPT and other MCP clients the user let use
-- agentZ through their account (worker/apps_oauth.ts). A row is one approval: made when the
-- user presses Allow, it holds a code for two minutes and then the hashes of the app's refresh
-- token. Connecting the same app again takes the old approval's place.
CREATE TABLE IF NOT EXISTS connected_apps (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  client_hash TEXT NOT NULL,          -- SHA-256 of the registered client id
  name TEXT NOT NULL,                 -- the name the app gave itself, cleaned
  goes_to TEXT NOT NULL,              -- the redirect's host; 'localhost' for an app on a computer
  access TEXT NOT NULL,               -- a level of worker/apps_levels.ts
  allowed_on TEXT NOT NULL,           -- "Chrome on macOS", the browser it was allowed from
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  last_machine TEXT,
  expires_at INTEGER NOT NULL,        -- two minutes for a code; then 30 days after the last use
  -- Until the code is used.
  redirect_uri TEXT,
  code_challenge TEXT,
  code_hash TEXT UNIQUE,
  -- Once it was: the refresh token's part that stays, and the last two of the part that changes.
  refresh_family TEXT UNIQUE,
  refresh_hash TEXT,
  previous_refresh_hash TEXT,
  refreshed_at INTEGER,               -- when the last of them was made
  UNIQUE (user_id, client_hash)
);

CREATE INDEX IF NOT EXISTS idx_connected_apps_expires_at ON connected_apps(expires_at);

-- What a machine's server takes of connected apps: its version of `/app/call`, 0 where its owner
-- lets none in, NULL for a server from before them.
ALTER TABLE relay_tunnels ADD COLUMN apps INTEGER;
