-- Usage telemetry (worker/telemetry.ts): what each install that shares its usage did on a day it
-- was used. An install is a random id the app made, tied to nobody.
CREATE TABLE IF NOT EXISTS telemetry_installs (
  id TEXT PRIMARY KEY,
  first_day TEXT NOT NULL,            -- 'YYYY-MM-DD', UTC
  last_day TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_telemetry_installs_first_day ON telemetry_installs(first_day);
CREATE INDEX IF NOT EXISTS idx_telemetry_installs_last_day ON telemetry_installs(last_day);

CREATE TABLE IF NOT EXISTS telemetry_days (
  day TEXT NOT NULL,
  install_id TEXT NOT NULL,
  version TEXT NOT NULL,
  platform TEXT NOT NULL,
  PRIMARY KEY (day, install_id)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_telemetry_days_install ON telemetry_days(install_id, day);

CREATE TABLE IF NOT EXISTS telemetry_messages (
  day TEXT NOT NULL,
  install_id TEXT NOT NULL,
  agent TEXT NOT NULL,
  messages INTEGER NOT NULL,
  PRIMARY KEY (day, install_id, agent)
) WITHOUT ROWID;
