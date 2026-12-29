// Cloud Relay tunnel broker on agent.1lc.uz (Cloudflare Tunnel allocation + reclamation).
// Provisions a single-level `<short>.1lc.uz` CNAME backed by a remotely managed Cloudflare
// Tunnel pointing to `http://127.0.0.1:<port>` on the host running `agentz-server`
// (relay_cloudflare.ts). Regular HTTP/WebSocket traffic flows directly from clients to
// Cloudflare Edge -> `cloudflared` -> `agentz-server`; this Worker is never in the way of it.
// Only connected apps' calls pass through it (apps_mcp.ts), read by nobody and kept nowhere.
//
// Two kinds of caller (relay_access.ts): a signed-in device (its session), which links a
// machine and asks for short-lived access credentials to the account's machines, and a linked
// machine's server (its own relay credential), which keeps its tunnel up with heartbeats,
// provisions it again after it was reclaimed, and unlinks.

import type { Env, SessionRow } from "./index.ts";
import { errorResponse, jsonResponse, nowSecs, readJson } from "./http.ts";
import {
  type CfConfig,
  configureTunnelIngress,
  createTunnel,
  deriveRelayLabel,
  ensureDnsRecord,
  getTunnelToken,
  loadCfConfig,
  teardownCloudflareResources,
  tunnelExists,
} from "./relay_cloudflare.ts";
import { machineFor, newMachineToken, signAccess, signingKey } from "./relay_access.ts";

/**
 * How old a machine's `last_seen_at` gets before a heartbeat that changes nothing else writes it
 * again. Only the reclaiming of tunnels idle for a week reads it, and machines beat every minute.
 */
const LAST_SEEN_REFRESH_SECS = 10 * 60;
const MACHINE_ID_RE = /^[a-zA-Z0-9._-]{4,128}$/;
const TUNNELS_PREFIX = "/api/relay/tunnels/";

interface RelayTunnelRow {
  machine_id: string;
  user_id: string;
  hostname: string;
  name: string;
  tunnel_id: string | null;
  dns_record_id: string | null;
  origin_port: number | null;
  generation: number;
  created_at: number;
  last_seen_at: number;
  reclaimed_at: number | null;
  machine_token_hash: string | null;
}

interface Tunnel {
  machine_id: string;
  hostname: string;
  tunnel_id: string;
  tunnel_token: string;
  generation: number;
}

function validateMachineId(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return MACHINE_ID_RE.test(trimmed) ? trimmed : null;
}

function machineName(raw: unknown): string {
  return (typeof raw === "string" ? raw.trim() : "").slice(0, 80) || "agentZ machine";
}

function validatePort(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isInteger(raw)) return null;
  if (raw < 1 || raw > 65535) return null;
  return raw;
}

function cfNotConfigured(): Response {
  return errorResponse(
    503,
    "Cloud Relay is not configured on this server (CF_API_TOKEN, CF_ACCOUNT_ID, CF_ZONE_ID)."
  );
}

function signingNotConfigured(): Response {
  return errorResponse(503, "Cloud Relay is not configured on this server (RELAY_SIGNING_KEY).");
}

/** A sign-in without Remember me reads the account and changes nothing of it. */
function readOnly(session: SessionRow): boolean {
  return session.remembered === 0;
}

function readOnlyRefusal(): Response {
  return errorResponse(
    403,
    "This browser was signed in without Remember me, so it can't change your account."
  );
}

/** The machine id in `/api/relay/tunnels/<id>[suffix]`, or null when the path isn't that. */
function machineInPath(path: string, suffix: string): string | null {
  if (!path.startsWith(TUNNELS_PREFIX) || !path.endsWith(suffix)) return null;
  const raw = path.slice(TUNNELS_PREFIX.length, path.length - suffix.length);
  if (!raw || raw.includes("/")) return null;
  try {
    return validateMachineId(decodeURIComponent(raw));
  } catch {
    return null;
  }
}

async function tunnelRow(env: Env, machineId: string): Promise<RelayTunnelRow | null> {
  return env.DB.prepare("SELECT * FROM relay_tunnels WHERE machine_id = ?")
    .bind(machineId)
    .first<RelayTunnelRow>();
}

function provisioningFailed(error: unknown): Response {
  const message = error instanceof Error ? error.message : "Failed to provision tunnel.";
  return errorResponse(502, message);
}

/** Tears a tunnel down, or logs what stays behind at Cloudflare for someone to delete there. */
async function teardownOrLog(
  cfg: CfConfig,
  tunnelId: string | null,
  dnsRecordId: string | null
): Promise<void> {
  try {
    await teardownCloudflareResources(cfg, tunnelId, dnsRecordId);
  } catch (error) {
    console.error(`left tunnel ${tunnelId} and DNS record ${dnsRecordId} at Cloudflare`, error);
  }
}

/**
 * The machine's tunnel, reused while Cloudflare still has it, else made again under the
 * hostname it had (`existing`, its row), or for the first time.
 */
async function ensureTunnel(
  env: Env,
  cfg: CfConfig,
  userId: string,
  machineId: string,
  name: string,
  port: number,
  existing: RelayTunnelRow | null
): Promise<Tunnel | Response> {
  const now = nowSecs();
  const label = await deriveRelayLabel(userId, machineId);
  const hostname = existing?.hostname || `${label}.${cfg.domain}`;

  // Only a tunnel Cloudflare says is gone is made again. Any other failure (its API down, too
  // many requests, the database) leaves the tunnel and its record, which likely still work.
  if (existing?.tunnel_id) {
    let tunnelToken: string | null = null;
    let dnsRecordId = existing.dns_record_id;
    try {
      if (await tunnelExists(cfg, existing.tunnel_id)) {
        if (existing.origin_port !== port) {
          await configureTunnelIngress(cfg, existing.tunnel_id, hostname, port);
        }
        // Puts back a record that went missing, without which the name leads nowhere.
        dnsRecordId = await ensureDnsRecord(cfg, hostname, existing.tunnel_id, dnsRecordId);
        tunnelToken = await getTunnelToken(cfg, existing.tunnel_id);
      }
    } catch (error) {
      return provisioningFailed(error);
    }
    if (tunnelToken) {
      await env.DB.prepare(
        "UPDATE relay_tunnels SET name = ?, dns_record_id = ?, origin_port = ?, last_seen_at = ?, " +
          "reclaimed_at = NULL WHERE machine_id = ?"
      )
        .bind(name, dnsRecordId, port, now, machineId)
        .run();
      return {
        machine_id: machineId,
        hostname,
        tunnel_id: existing.tunnel_id,
        tunnel_token: tunnelToken,
        generation: existing.generation,
      };
    }
  }

  const nextGeneration = (existing?.generation ?? 0) + 1;
  // Cloudflare refuses a name a tunnel has already, so one left behind (a teardown that failed,
  // an answer that was lost) would keep this machine from ever being linked again.
  const suffix = crypto.randomUUID().slice(0, 8);
  const tunnelName = `agentz-${label}-g${nextGeneration}-${suffix}`;
  let tunnel: { id: string; token: string } | null = null;
  let dnsRecordId: string | null = null;
  try {
    tunnel = await createTunnel(cfg, tunnelName);
    await configureTunnelIngress(cfg, tunnel.id, hostname, port);
    dnsRecordId = await ensureDnsRecord(cfg, hostname, tunnel.id, existing?.dns_record_id ?? null);
  } catch (error) {
    if (tunnel) {
      await teardownOrLog(cfg, tunnel.id, dnsRecordId);
    }
    return provisioningFailed(error);
  }

  if (existing) {
    await env.DB.prepare(
      "UPDATE relay_tunnels SET name = ?, tunnel_id = ?, dns_record_id = ?, origin_port = ?, " +
        "generation = ?, last_seen_at = ?, reclaimed_at = NULL WHERE machine_id = ?"
    )
      .bind(name, tunnel.id, dnsRecordId, port, nextGeneration, now, machineId)
      .run();
  } else {
    await env.DB.prepare(
      "INSERT INTO relay_tunnels (machine_id, user_id, hostname, name, tunnel_id, dns_record_id, " +
        "origin_port, generation, created_at, last_seen_at, reclaimed_at) " +
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)"
    )
      .bind(machineId, userId, hostname, name, tunnel.id, dnsRecordId, port, nextGeneration, now, now)
      .run();
  }

  return {
    machine_id: machineId,
    hostname,
    tunnel_id: tunnel.id,
    tunnel_token: tunnel.token,
    generation: nextGeneration,
  };
}

/**
 * Notes what the machine takes of connected apps, as it says it with each ensure and
 * heartbeat: its version of `/app/call`, 0 with its switch off, nothing from an older server.
 */
async function noteApps(env: Env, machineId: string, body: unknown): Promise<void> {
  const said = (body as { apps?: unknown } | null)?.apps;
  const apps = typeof said === "number" && Number.isInteger(said) && said >= 0 ? said : null;
  await env.DB.prepare("UPDATE relay_tunnels SET apps = ?1 WHERE machine_id = ?2 AND apps IS NOT ?1")
    .bind(apps, machineId)
    .run();
}

/** Notes a heartbeat, and moves the tunnel to the port the machine listens on now. */
async function heartbeat(env: Env, existing: RelayTunnelRow, request: Request): Promise<Response | null> {
  if (!existing.tunnel_id) {
    return errorResponse(410, "Tunnel was reclaimed while offline.", { reclaimed: true });
  }
  const body = await readJson<{ port?: unknown; name?: unknown }>(request);
  await noteApps(env, existing.machine_id, body);
  const port = body?.port !== undefined ? validatePort(body.port) : existing.origin_port;
  if (body?.port !== undefined && !port) {
    return errorResponse(400, "Invalid local port.");
  }
  const name =
    typeof body?.name === "string" && body.name.trim()
      ? body.name.trim().slice(0, 80)
      : existing.name;

  if (port && port !== existing.origin_port) {
    const cfg = loadCfConfig(env);
    if (cfg) {
      try {
        await configureTunnelIngress(cfg, existing.tunnel_id, existing.hostname, port);
      } catch (error) {
        const message = error instanceof Error ? error.message : "Failed to update tunnel port.";
        return errorResponse(502, message);
      }
    }
  }

  const now = nowSecs();
  const changed = name !== existing.name || (port !== null && port !== existing.origin_port);
  if (!changed && now - existing.last_seen_at < LAST_SEEN_REFRESH_SECS) return null;
  await env.DB.prepare(
    "UPDATE relay_tunnels SET name = ?, origin_port = ?, last_seen_at = ? WHERE machine_id = ?"
  )
    .bind(name, port ?? existing.origin_port, now, existing.machine_id)
    .run();
  return null;
}

/** Deletes the machine's tunnel, DNS record and row, and with it its relay credential. */
async function unlink(env: Env, existing: RelayTunnelRow): Promise<void> {
  const cfg = loadCfConfig(env);
  if (cfg) {
    await teardownOrLog(cfg, existing.tunnel_id, existing.dns_record_id);
  }
  await env.DB.prepare("DELETE FROM relay_tunnels WHERE machine_id = ?")
    .bind(existing.machine_id)
    .run();
}

/** What a machine verifies access credentials against, sent on every answer it gets. */
async function machineKeys(env: Env, userId: string): Promise<Record<string, string> | null> {
  const key = await signingKey(env);
  return key ? { account_id: userId, access_key: key.publicKey } : null;
}

/** The relay endpoints a signed-in device calls. */
export async function handleRelayApi(
  request: Request,
  env: Env,
  session: SessionRow
): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method;

  // A short-lived credential for one of the account's machines, by its relay hostname.
  if (path === "/api/relay/access" && method === "POST") {
    const key = await signingKey(env);
    if (!key) return signingNotConfigured();
    const body = await readJson<{ hostname?: unknown }>(request);
    const hostname = typeof body?.hostname === "string" ? body.hostname.trim().toLowerCase() : "";
    if (!hostname) {
      return errorResponse(400, "A machine's relay hostname is required.");
    }
    const row = await env.DB.prepare(
      "SELECT machine_id, hostname FROM relay_tunnels WHERE hostname = ? AND user_id = ?"
    )
      .bind(hostname, session.user_id)
      .first<{ machine_id: string; hostname: string }>();
    if (!row) {
      return errorResponse(404, "That machine isn't linked to Cloud Relay on your account.");
    }
    const signed = await signAccess(key, session, row.machine_id, nowSecs());
    return jsonResponse({
      credential: signed.credential,
      machine_id: row.machine_id,
      hostname: row.hostname,
      expires_at: signed.expiresAt,
    });
  }

  // Linking: an app asks with its session, and brings the machine's server what this answers,
  // with a relay credential of the machine's own.
  if (path === "/api/relay/tunnels/ensure" && method === "POST") {
    if (readOnly(session)) return readOnlyRefusal();
    const cfg = loadCfConfig(env);
    if (!cfg) return cfNotConfigured();
    const keys = await machineKeys(env, session.user_id);
    if (!keys) return signingNotConfigured();
    const body = await readJson<{ machine_id?: unknown; name?: unknown; port?: unknown }>(request);
    const machineId = validateMachineId(body?.machine_id);
    const port = validatePort(body?.port);
    if (!machineId || !port) {
      return errorResponse(400, "Valid machine_id and local port are required.");
    }
    const name = machineName(body?.name);

    const existing = await tunnelRow(env, machineId);
    if (existing && existing.user_id !== session.user_id) {
      return errorResponse(409, "This machine is already linked to another account.");
    }
    if (!existing) {
      const countRow = await env.DB.prepare(
        "SELECT COUNT(*) AS count FROM relay_tunnels WHERE user_id = ?"
      )
        .bind(session.user_id)
        .first<{ count: number }>();
      if ((countRow?.count ?? 0) >= cfg.maxTunnels) {
        return errorResponse(
          403,
          `Tunnel limit reached (${cfg.maxTunnels} machines per account). Unlink an unused machine first.`
        );
      }
    }

    const tunnel = await ensureTunnel(env, cfg, session.user_id, machineId, name, port, existing);
    if (tunnel instanceof Response) return tunnel;
    await noteApps(env, machineId, body);
    // Each link replaces the machine's credential: only the server that linked holds it.
    const machineToken = await newMachineToken();
    await env.DB.prepare("UPDATE relay_tunnels SET machine_token_hash = ? WHERE machine_id = ?")
      .bind(machineToken.hash, machineId)
      .run();
    return jsonResponse({ ...tunnel, ...keys, relay_token: machineToken.token });
  }

  const heartbeatOf = machineInPath(path, "/heartbeat");
  if (heartbeatOf && method === "POST") {
    const existing = await tunnelRow(env, heartbeatOf);
    if (!existing || existing.user_id !== session.user_id) {
      return errorResponse(404, "Machine is not linked to this account.");
    }
    // A machine linked before relay credentials still beats on the session that linked it,
    // until its server updates and swaps that for a credential of its own (the user's word of
    // December 16, 2026: a machine linked then keeps working without being linked again).
    if (existing.machine_token_hash !== null) {
      return errorResponse(403, "This machine beats with its own relay credential.");
    }
    const failed = await heartbeat(env, existing, request);
    return failed ?? jsonResponse({ ok: true, hostname: existing.hostname });
  }

  const unlinked = machineInPath(path, "");
  if (unlinked && method === "DELETE") {
    if (readOnly(session)) return readOnlyRefusal();
    const existing = await tunnelRow(env, unlinked);
    if (existing && existing.user_id === session.user_id) {
      await unlink(env, existing);
    }
    return jsonResponse({ ok: true });
  }

  return errorResponse(404, "Not found.");
}

/**
 * The relay endpoints a linked machine's server calls with its relay credential: its own
 * tunnel's ensure, heartbeat and unlink, and nothing else.
 */
export async function handleMachineRelayApi(
  request: Request,
  env: Env,
  token: string
): Promise<Response> {
  const machine = await machineFor(env.DB, token);
  if (!machine) {
    return errorResponse(401, "Cloud Relay's link to this machine was removed.");
  }
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method;
  const notItsOwn = () =>
    errorResponse(403, "A machine's relay credential works only for its own relay.");

  if (path === "/api/relay/tunnels/ensure" && method === "POST") {
    const cfg = loadCfConfig(env);
    if (!cfg) return cfNotConfigured();
    const keys = await machineKeys(env, machine.user_id);
    if (!keys) return signingNotConfigured();
    const body = await readJson<{ machine_id?: unknown; name?: unknown; port?: unknown }>(request);
    const port = validatePort(body?.port);
    if (validateMachineId(body?.machine_id) !== machine.machine_id) return notItsOwn();
    if (!port) return errorResponse(400, "A valid local port is required.");
    const name = machineName(body?.name);
    const existing = await tunnelRow(env, machine.machine_id);
    const tunnel = await ensureTunnel(
      env,
      cfg,
      machine.user_id,
      machine.machine_id,
      name,
      port,
      existing
    );
    if (tunnel instanceof Response) return tunnel;
    await noteApps(env, machine.machine_id, body);
    return jsonResponse({ ...tunnel, ...keys });
  }

  const heartbeatOf = machineInPath(path, "/heartbeat");
  if (heartbeatOf && method === "POST") {
    if (heartbeatOf !== machine.machine_id) return notItsOwn();
    const existing = await tunnelRow(env, machine.machine_id);
    if (!existing) return errorResponse(401, "Cloud Relay's link to this machine was removed.");
    const failed = await heartbeat(env, existing, request);
    if (failed) return failed;
    const keys = await machineKeys(env, machine.user_id);
    return jsonResponse({ ok: true, hostname: existing.hostname, ...keys });
  }

  const unlinked = machineInPath(path, "");
  if (unlinked && method === "DELETE") {
    if (unlinked !== machine.machine_id) return notItsOwn();
    const existing = await tunnelRow(env, machine.machine_id);
    if (existing) await unlink(env, existing);
    return jsonResponse({ ok: true });
  }

  return notItsOwn();
}

export async function deleteAllUserRelayTunnels(env: Env, userId: string): Promise<void> {
  const cfg = loadCfConfig(env);
  const { results } = await env.DB.prepare(
    "SELECT machine_id, tunnel_id, dns_record_id FROM relay_tunnels WHERE user_id = ?"
  )
    .bind(userId)
    .all<{ machine_id: string; tunnel_id: string | null; dns_record_id: string | null }>();

  if (cfg) {
    for (const row of results) {
      await teardownOrLog(cfg, row.tunnel_id, row.dns_record_id);
    }
  }
  await env.DB.prepare("DELETE FROM relay_tunnels WHERE user_id = ?").bind(userId).run();
}

/**
 * Reclaims the tunnels and DNS records of machines away longer than `RELAY_IDLE_RECLAIM_SECS`
 * (a week by default). The row, its hostname and the machine's relay credential stay: a
 * machine that comes back provisions a tunnel again under the name it had.
 */
export async function reclaimIdleTunnels(env: Env): Promise<number> {
  const cfg = loadCfConfig(env);
  if (!cfg) return 0;
  const now = nowSecs();
  const cutoff = now - cfg.idleReclaimSecs;
  const { results } = await env.DB.prepare(
    "SELECT machine_id, tunnel_id, dns_record_id FROM relay_tunnels " +
      "WHERE tunnel_id IS NOT NULL AND last_seen_at < ?"
  )
    .bind(cutoff)
    .all<{ machine_id: string; tunnel_id: string | null; dns_record_id: string | null }>();

  let reclaimed = 0;
  for (const row of results) {
    try {
      await teardownCloudflareResources(cfg, row.tunnel_id, row.dns_record_id);
      // Also for a machine that beat meanwhile: its tunnel is gone, and its next heartbeat has
      // to hear that. One that got a new tunnel meanwhile keeps it.
      await env.DB.prepare(
        "UPDATE relay_tunnels SET tunnel_id = NULL, dns_record_id = NULL, reclaimed_at = ? " +
          "WHERE machine_id = ? AND tunnel_id = ?"
      )
        .bind(now, row.machine_id, row.tunnel_id)
        .run();
      reclaimed += 1;
    } catch {
      // Leave row intact so the next scheduled sweep retries cleanly.
    }
  }
  return reclaimed;
}
