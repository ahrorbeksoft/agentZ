// agentz-telemetry.1lc.uz: how many use agentZ, for its owner alone. The apps report to the web
// app's Worker (`site/web/worker/telemetry.ts`), and this one reads its database. It's a site of
// its own as the web app answers every address of agent.1lc.uz in a browser that has it.
//
// The whole site is behind Cloudflare Access (the "agentZ telemetry" application, the account
// owner's Cloudflare login only). The Worker checks Access's token again, so it stays closed if
// the application is ever removed or the Worker is reached some other way.

import { errorResponse, jsonResponse } from "../web/worker/http.ts";
import type { D1Database } from "../web/worker/index.ts";
import { DAY_MS, dayOf } from "../web/worker/telemetry.ts";
import { PAGE } from "./page.ts";

interface Env {
  DB: D1Database;
  /** Cloudflare Access's team domain and this site's application. */
  ACCESS_TEAM_DOMAIN?: string;
  ACCESS_AUD?: string;
}

const RANGES = [30, 90];
const RETENTION_WEEKS = 8;

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    try {
      return await serve(request, env);
    } catch (error) {
      console.error(`${request.method} ${new URL(request.url).pathname}:`, error);
      return errorResponse(500, "Couldn't read the numbers. Try again in a minute.");
    }
  },
};

function daysBefore(day: string, days: number): string {
  return dayOf(Date.parse(day) - days * DAY_MS);
}

/** /, the page, and /data, what it shows. */
async function serve(request: Request, env: Env): Promise<Response> {
  if (!(await isLetInByAccess(request, env))) {
    return new Response("Forbidden", { status: 403, headers: { "Cache-Control": "no-store" } });
  }
  const url = new URL(request.url);
  if (request.method !== "GET") return errorResponse(405, "Only GET.");
  if (url.pathname === "/data") {
    const asked = Number(url.searchParams.get("days"));
    const range = RANGES.includes(asked) ? asked : RANGES[0];
    return jsonResponse(await statistics(env.DB, dayOf(Date.now()), range));
  }
  if (url.pathname !== "/") {
    return new Response("Not found", { status: 404 });
  }
  return new Response(PAGE, {
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "no-store",
      "Content-Security-Policy":
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; " +
        "connect-src 'self'; img-src data:; base-uri 'none'; frame-ancestors 'none'",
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
  const { ACCESS_TEAM_DOMAIN: team, ACCESS_AUD: audience } = env;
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
