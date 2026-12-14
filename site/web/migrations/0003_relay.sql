-- Cloud Relay tunnels: Cloudflare Tunnel broker for agentz-server instances.
-- Regular HTTP/WebSocket traffic flows directly from client -> Cloudflare Edge -> cloudflared -> agentz-server.
CREATE TABLE IF NOT EXISTS relay_tunnels (
  machine_id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  hostname TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  tunnel_id TEXT,
  dns_record_id TEXT,
  origin_port INTEGER,
  generation INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  reclaimed_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_relay_tunnels_user_id ON relay_tunnels(user_id);
CREATE INDEX IF NOT EXISTS idx_relay_tunnels_last_seen ON relay_tunnels(last_seen_at);
