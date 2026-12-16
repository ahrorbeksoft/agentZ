-- A browser signed in without Remember me (the user's decision of December 16, 2026, for
-- public computers): its session ends after 2 hours unused and 12 hours at most, where a
-- remembered one slides for 30 days. `ends_at` is that hard end; NULL for remembered sessions.
ALTER TABLE sessions ADD COLUMN remembered INTEGER NOT NULL DEFAULT 1;
ALTER TABLE sessions ADD COLUMN ends_at INTEGER;
