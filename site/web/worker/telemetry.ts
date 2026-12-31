// Usage telemetry, after t3code's: the apps that share their usage (Settings › General › Privacy,
// on by default) report the days they were used under a random install id
// (`crates/app/src/telemetry.rs`), and /telemetry shows the owner how many use agentZ. No
// address, account, name or text is kept with a report: only the version, the platform and how
// many messages went to each agent.
//
// /telemetry is behind Cloudflare Access (the "agentZ telemetry" application, the account
// owner's Cloudflare login only). The Worker checks Access's token again, so the page stays
// closed if the application is ever removed or the Worker is reached some other way.

import { errorResponse, jsonResponse, readJson } from "./http.ts";
import type { D1Database, Env } from "./index.ts";
import { TELEMETRY_PAGE } from "./telemetry_page.ts";

/** How far back an app may still report a day it couldn't before: `KEPT_DAYS` in telemetry.rs. */
const REPORTED_DAYS = 7;
/** Reports go after 13 months, a year to compare with. */
const KEPT_DAYS = 396;
const RANGES = [30, 90];
const RETENTION_WEEKS = 8;
const MAX_AGENTS = 40;
const DAY_MS = 24 * 60 * 60 * 1000;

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

function dayOf(time: number): string {
  return new Date(time).toISOString().slice(0, 10);
}

function daysBefore(day: string, days: number): string {
  return dayOf(Date.parse(day) - days * DAY_MS);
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

/** /telemetry, the page, and /telemetry/data, what it shows. */
export async function serveTelemetry(request: Request, env: Env): Promise<Response> {
  if (!(await isLetInByAccess(request, env))) {
    return new Response("Forbidden", { status: 403, headers: { "Cache-Control": "no-store" } });
  }
  const url = new URL(request.url);
  if (request.method !== "GET") return errorResponse(405, "Only GET.");
  if (url.pathname === "/telemetry/data") {
    const asked = Number(url.searchParams.get("days"));
    const range = RANGES.includes(asked) ? asked : RANGES[0];
    return jsonResponse(await statistics(env.DB, dayOf(Date.now()), range));
  }
  if (url.pathname !== "/telemetry" && url.pathname !== "/telemetry/") {
    return new Response("Not found", { status: 404 });
  }
  return new Response(TELEMETRY_PAGE, {
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "no-store",
      "Content-Security-Policy":
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; " +
        "connect-src 'self'; img-src 'self'; base-uri 'none'; frame-ancestors 'none'",
      "Referrer-Policy": "no-referrer",
    },
  });
}

/** `today` is under way, so the averages and retention leave it out; the charts end with it. */
async function statistics(db: D1Database, today: string, range: number) {
  const from = daysBefore(today, range - 1);
  const all = async <T>(query: string, ...values: unknown[]) =>
    (await db.prepare(query).bind(...values).all<T>()).results;
  const active = (days: number) =>
    all<{ day: string; users: number }>(
      "WITH RECURSIVE days(day) AS (SELECT ?1 UNION ALL " +
        "SELECT date(day, '+1 day') FROM days WHERE day < ?2) " +
        "SELECT days.day AS day, count(DISTINCT t.install_id) AS users FROM days " +
        "LEFT JOIN telemetry_days t ON t.day BETWEEN date(days.day, ?3) AND days.day " +
        "GROUP BY days.day ORDER BY days.day",
      from,
      today,
      `-${days - 1} days`
    );
  const lastDay = (column: string) =>
    // Each install once, by the last day it was used in the range.
    all<{ name: string; users: number }>(
      `SELECT t.${column} AS name, count(*) AS users FROM telemetry_days t JOIN ` +
        "(SELECT install_id, max(day) AS day FROM telemetry_days WHERE day BETWEEN ?1 AND ?2 " +
        "GROUP BY install_id) last ON last.install_id = t.install_id AND last.day = t.day " +
        `GROUP BY t.${column} ORDER BY users DESC, name DESC`,
      from,
      today
    );
  const [daily, weekly, monthly, added, messages, agents, platforms, versions, total] = await Promise.all([
      active(1),
      active(7),
      active(30),
      all<{ day: string; users: number }>(
        "SELECT first_day AS day, count(*) AS users FROM telemetry_installs " +
          "WHERE first_day BETWEEN ?1 AND ?2 GROUP BY first_day",
        from,
        today
      ),
      all<{ day: string; messages: number }>(
        "SELECT day, sum(messages) AS messages FROM telemetry_messages " +
          "WHERE day BETWEEN ?1 AND ?2 GROUP BY day",
        from,
        today
      ),
      all<{ name: string; users: number; messages: number }>(
        "SELECT agent AS name, count(DISTINCT install_id) AS users, sum(messages) AS messages " +
          "FROM telemetry_messages WHERE day BETWEEN ?1 AND ?2 AND messages > 0 " +
          "GROUP BY agent ORDER BY users DESC, messages DESC",
        from,
        today
      ),
      lastDay("platform"),
      lastDay("version"),
      all<{ users: number }>("SELECT count(*) AS users FROM telemetry_installs"),
    ]);
  const addedOn = new Map(added.map((row) => [row.day, row.users]));
  const messagesOn = new Map(messages.map((row) => [row.day, row.messages]));
  return {
    today,
    range,
    total: total[0]?.users ?? 0,
    days: daily.map(({ day, users }, index) => ({
      day,
      daily: users,
      weekly: weekly[index].users,
      monthly: monthly[index].users,
      added: addedOn.get(day) ?? 0,
      messages: messagesOn.get(day) ?? 0,
    })),
    agents,
    platforms,
    versions,
    retention: await retention(all, today),
  };
}

/**
 * Of the installs new in each of the last weeks (Monday to Sunday), how many were used again in
 * each week of their own after: days 7 to 13 since their first day, 14 to 20, and so on. A week
 * some of them haven't finished yet is null.
 */
async function retention(
  all: <T>(query: string, ...values: unknown[]) => Promise<T[]>,
  today: string
) {
  const weekday = (new Date(today).getUTCDay() + 6) % 7;
  const thisWeek = daysBefore(today, weekday);
  const from = daysBefore(thisWeek, 7 * RETENTION_WEEKS);
  const monday = "date(i.first_day, '-6 days', 'weekday 1')";
  const [sizes, returned] = await Promise.all([
    all<{ week: string; users: number }>(
      `SELECT ${monday} AS week, count(*) AS users FROM telemetry_installs i ` +
        "WHERE i.first_day >= ?1 GROUP BY week",
      from
    ),
    all<{ week: string; later: number; users: number }>(
      `SELECT ${monday} AS week, ` +
        "CAST(julianday(t.day) - julianday(i.first_day) AS INTEGER) / 7 AS later, " +
        "count(DISTINCT i.id) AS users FROM telemetry_installs i " +
        "JOIN telemetry_days t ON t.install_id = i.id " +
        "WHERE i.first_day >= ?1 GROUP BY week, later",
      from
    ),
  ]);
  const users = new Map(returned.map((row) => [`${row.week} ${row.later}`, row.users]));
  return sizes
    .sort((a, b) => a.week.localeCompare(b.week))
    .map(({ week, users: size }) => ({
      week,
      size,
      returned: Array.from({ length: RETENTION_WEEKS }, (_, index) => {
        const later = index + 1;
        // Sunday's installs finish the week last.
        const finished = daysBefore(week, -(6 + 7 * later + 6)) < today;
        return finished ? (users.get(`${week} ${later}`) ?? 0) : null;
      }),
    }));
}

interface AccessKey extends JsonWebKey {
  kid: string;
}

let accessKeys: { team: string; keys: AccessKey[] } | null = null;

async function accessKey(team: string, kid: string): Promise<AccessKey | undefined> {
  const known = accessKeys?.team === team ? accessKeys.keys.find((key) => key.kid === kid) : null;
  if (known) return known;
  // Access changes its keys every few weeks.
  const response = await fetch(`https://${team}/cdn-cgi/access/certs`);
  if (!response.ok) throw new Error(`reading Access's keys: ${response.status}`);
  const { keys } = (await response.json()) as { keys: AccessKey[] };
  accessKeys = { team, keys };
  return keys.find((key) => key.kid === kid);
}

function decoded(part: string): Uint8Array<ArrayBuffer> {
  const binary = atob(part.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(binary, (char) => char.charCodeAt(0));
}

/** The request came through Access's sign-in for this application. */
async function isLetInByAccess(request: Request, env: Env): Promise<boolean> {
  const token = request.headers.get("Cf-Access-Jwt-Assertion");
  const { ACCESS_TEAM_DOMAIN: team, TELEMETRY_ACCESS_AUD: audience } = env;
  if (!token || !team || !audience) return false;
  const parts = token.split(".");
  if (parts.length !== 3) return false;
  let header, claims, signature;
  try {
    header = JSON.parse(new TextDecoder().decode(decoded(parts[0])));
    claims = JSON.parse(new TextDecoder().decode(decoded(parts[1])));
    signature = decoded(parts[2]);
  } catch {
    return false;
  }
  if (header?.alg !== "RS256" || typeof header.kid !== "string") return false;
  const now = Date.now() / 1000;
  const audiences = Array.isArray(claims?.aud) ? claims.aud : [claims?.aud];
  if (!audiences.includes(audience) || claims.iss !== `https://${team}`) return false;
  if (typeof claims.exp !== "number" || claims.exp <= now) return false;
  if (typeof claims.nbf === "number" && claims.nbf > now + 60) return false;
  const jwk = await accessKey(team, header.kid);
  if (!jwk) return false;
  const algorithm = { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" };
  const key = await crypto.subtle.importKey("jwk", jwk, algorithm, false, ["verify"]);
  const signed = new TextEncoder().encode(`${parts[0]}.${parts[1]}`);
  return crypto.subtle.verify(algorithm.name, key, signature, signed);
}
