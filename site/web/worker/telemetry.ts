// Usage telemetry, after t3code's: the apps that share their usage (Settings › General › Privacy,
// on by default) report the days they were used under a random install id
// (`crates/app/src/telemetry.rs`). No address, account, name or text is kept with a report: only
// the version, the platform and how many messages went to each agent. The owner sees the numbers
// on a site of its own (`site/telemetry`), which reads the same database.

import { errorResponse, jsonResponse, readJson } from "./http.ts";
import type { Env } from "./index.ts";

/** How far back an app may still report a day it couldn't before: `KEPT_DAYS` in telemetry.rs. */
const REPORTED_DAYS = 7;
/** Reports go after 13 months, a year to compare with. */
const KEPT_DAYS = 396;
const MAX_AGENTS = 40;
export const DAY_MS = 24 * 60 * 60 * 1000;

const INSTALL_RE = /^[0-9a-f]{32}$/;
const DAY_RE = /^\d{4}-\d{2}-\d{2}$/;
const VERSION_RE = /^\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.]{1,16})?$/;
const AGENT_RE = /^[a-z0-9][a-z0-9._-]{0,47}$/;
const PLATFORM_RE = /^(web|(macos|linux|windows)-(aarch64|x86_64))$/;

interface DayReport {
  day: string;
  version: string;
  platform: string;
  messages: [string, number][];
}

export function dayOf(time: number): string {
  return new Date(time).toISOString().slice(0, 10);
}

function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= 100_000;
}

function dayReport(value: unknown, now: number): DayReport | null {
  if (typeof value !== "object" || value === null) return null;
  const { day, version, platform, messages } = value as Record<string, unknown>;
  if (typeof day !== "string" || !DAY_RE.test(day)) return null;
  // A clock a little ahead may be in tomorrow already.
  if (day < dayOf(now - REPORTED_DAYS * DAY_MS) || day > dayOf(now + DAY_MS)) return null;
  if (typeof version !== "string" || !VERSION_RE.test(version)) return null;
  if (typeof platform !== "string" || !PLATFORM_RE.test(platform)) return null;
  if (typeof messages !== "object" || messages === null) return null;
  const counts = Object.entries(messages);
  if (counts.length > MAX_AGENTS) return null;
  if (!counts.every(([agent, count]) => AGENT_RE.test(agent) && isCount(count))) return null;
  return { day, version, platform, messages: counts };
}

/**
 * An app's report: each day's totals so far, which take the place of what it reported of the day
 * before, so one sent again counts once.
 */
export async function takeReport(request: Request, env: Env): Promise<Response> {
  const body = await readJson<{ install?: unknown; days?: unknown }>(request);
  const install = body?.install;
  const now = Date.now();
  if (typeof install !== "string" || !INSTALL_RE.test(install)) {
    return errorResponse(400, "install must be 32 hexadecimal digits.");
  }
  if (!Array.isArray(body?.days) || !body.days.length || body.days.length > REPORTED_DAYS + 2) {
    return errorResponse(400, "days must list the days to report.");
  }
  const days = body.days.map((day) => dayReport(day, now));
  if (!days.every((day) => day !== null)) {
    return errorResponse(400, "One of the days isn't a report.");
  }
  await env.DB.batch(
    days.flatMap(({ day, version, platform, messages }) => [
      env.DB.prepare(
        "INSERT INTO telemetry_installs (id, first_day, last_day) VALUES (?1, ?2, ?2) " +
          "ON CONFLICT(id) DO UPDATE SET first_day = min(first_day, excluded.first_day), " +
          "last_day = max(last_day, excluded.last_day)"
      ).bind(install, day),
      env.DB.prepare(
        "INSERT INTO telemetry_days (day, install_id, version, platform) VALUES (?, ?, ?, ?) " +
          "ON CONFLICT(day, install_id) DO UPDATE SET " +
          "version = excluded.version, platform = excluded.platform"
      ).bind(day, install, version, platform),
      ...messages.map(([agent, count]) =>
        env.DB.prepare(
          "INSERT INTO telemetry_messages (day, install_id, agent, messages) VALUES (?, ?, ?, ?) " +
            "ON CONFLICT(day, install_id, agent) DO UPDATE SET messages = excluded.messages"
        ).bind(day, install, agent, count)
      ),
    ])
  );
  return jsonResponse({ ok: true });
}

export async function deleteOldReports(env: Env): Promise<void> {
  const oldest = dayOf(Date.now() - KEPT_DAYS * DAY_MS);
  await env.DB.batch([
    env.DB.prepare("DELETE FROM telemetry_messages WHERE day < ?").bind(oldest),
    env.DB.prepare("DELETE FROM telemetry_days WHERE day < ?").bind(oldest),
    env.DB.prepare("DELETE FROM telemetry_installs WHERE last_day < ?").bind(oldest),
  ]);
}
