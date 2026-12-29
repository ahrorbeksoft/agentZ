// Whether this Worker can reach the account's machines through their Cloud Relay tunnels, which
// no local test shows: Cloudflare decides how a Worker's own request to a name of the same zone
// is answered. A signed-in device asks `GET /api/relay/reach` (a browser signed in to the
// account just opens it) and gets what each machine's server answered to a plain request of `/`
// and how long it took. It sends nothing of the account's along and changes nothing.

import type { Env, SessionRow } from "./index.ts";

/** How long a machine has to answer. */
const REACH_TIMEOUT_MS = 10_000;
/** The machines asked at once: Cloud Relay's limit is 5 an account. */
const MAX_MACHINES = 10;

interface Reached {
  name: string;
  hostname: string;
  last_seen_at: number;
  /** The HTTP status, or null when no answer came. */
  status: number | null;
  /** How the answer starts, which tells a machine's own from Cloudflare's error page. */
  answer: string;
  milliseconds: number;
}

async function reach(row: { name: string; hostname: string; last_seen_at: number }): Promise<Reached> {
  const started = Date.now();
  let status: number | null = null;
  let answer = "";
  try {
    const response = await fetch(`https://${row.hostname}/`, {
      // Another place is no answer of the machine's.
      redirect: "manual",
      signal: AbortSignal.timeout(REACH_TIMEOUT_MS),
    });
    status = response.status;
    answer = (await response.text()).slice(0, 200);
  } catch (error) {
    answer = error instanceof Error ? error.message : String(error);
  }
  return { ...row, status, answer, milliseconds: Date.now() - started };
}

export async function reachMachines(env: Env, session: SessionRow): Promise<Response> {
  const { results } = await env.DB.prepare(
    "SELECT name, hostname, last_seen_at FROM relay_tunnels " +
      "WHERE user_id = ? AND tunnel_id IS NOT NULL ORDER BY last_seen_at DESC LIMIT ?"
  )
    .bind(session.user_id, MAX_MACHINES)
    .all<{ name: string; hostname: string; last_seen_at: number }>();
  const machines = await Promise.all(results.map(reach));
  return new Response(JSON.stringify({ machines }, null, 2), {
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}
