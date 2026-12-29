-- What the salts prelogin answers for names nobody has are made from, so they can't be told
-- from a real account's. Made here, so a deployment without the PRELOGIN_PEPPER secret has one
-- of its own that nobody can read in the source.
CREATE TABLE IF NOT EXISTS server_secrets (
  name TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

INSERT OR IGNORE INTO server_secrets (name, value)
VALUES ('prelogin_pepper', lower(hex(randomblob(32))));
