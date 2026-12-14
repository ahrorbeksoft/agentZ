// Cloud Relay tunnel broker on agent.1lc.uz (Cloudflare Tunnel allocation + idle reclamation).
// Provisions a single-level `<short>.1lc.uz` CNAME (covered by Cloudflare free Universal SSL)
// backed by a remotely managed Cloudflare Tunnel pointing to `http://127.0.0.1:<port>` on the
// host running `agentz-server`. Regular HTTP/WebSocket traffic flows directly from clients to
// Cloudflare Edge -> `cloudflared` -> `agentz-server`; this Worker is never in the data path.

import type { D1Database, Env, SessionRow } from "./index.ts";

const DEFAULT_RELAY_DOMAIN = "1lc.uz";
const DEFAULT_MAX_TUNNELS_PER_USER = 5;
const DEFAULT_IDLE_RECLAIM_SECS = 30 * 60;
const ONLINE_WINDOW_SECS = 180;
const DEFAULT_CF_API_BASE = "https://api.cloudflare.com/client/v4";
const MACHINE_ID_RE = /^[a-zA-Z0-9._-]{4,128}$/;

const encoder = new TextEncoder();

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
}

interface CfConfig {
  token: string;
  accountId: string;
  zoneId: string;
  domain: string;
  apiBase: string;
  maxTunnels: number;
  idleReclaimSecs: number;
}

interface CfEnvelope<T> {
  success: boolean;
  result?: T;
  errors?: Array<{ code?: number; message?: string }>;
}

function nowSecs(): number {
  return Math.floor(Date.now() / 1000);
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}

function errorResponse(status: number, message: string, extra?: Record<string, unknown>): Response {
  return jsonResponse({ error: message, ...extra }, status);
}

async function readJson<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T;
  } catch {
    return null;
  }
}

function parsePositiveInt(raw: string | undefined, fallback: number): number {
  if (!raw) return fallback;
  const parsed = Number.parseInt(raw, 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

function loadCfConfig(env: Env): CfConfig | null {
  const token = env.CF_API_TOKEN?.trim();
  const accountId = env.CF_ACCOUNT_ID?.trim();
  const zoneId = env.CF_ZONE_ID?.trim();
  if (!token || !accountId || !zoneId) {
    return null;
  }
  const domain = (env.RELAY_DOMAIN?.trim() || DEFAULT_RELAY_DOMAIN).replace(/^\.+|\.+$/g, "");
  const apiBase = (env.CF_API_BASE_URL?.trim() || DEFAULT_CF_API_BASE).replace(/\/+$/, "");
  return {
    token,
    accountId,
    zoneId,
    domain,
    apiBase,
    maxTunnels: parsePositiveInt(env.MAX_TUNNELS_PER_USER, DEFAULT_MAX_TUNNELS_PER_USER),
    idleReclaimSecs: parsePositiveInt(env.RELAY_IDLE_RECLAIM_SECS, DEFAULT_IDLE_RECLAIM_SECS),
  };
}

async function deriveRelayLabel(userId: string, machineId: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    encoder.encode(`agentz-relay-v1:${userId}:${machineId}`)
  );
  const hex = Array.from(new Uint8Array(digest).slice(0, 6))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  return `t-${hex}`;
}

async function cfRequest<T>(
  cfg: CfConfig,
  method: string,
  path: string,
  body?: unknown,
  allow404 = false
): Promise<T | null> {
  const response = await fetch(`${cfg.apiBase}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${cfg.token}`,
      "Content-Type": "application/json",
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (allow404 && response.status === 404) {
    return null;
  }
  const text = await response.text();
  let parsed: CfEnvelope<T> | null = null;
  try {
    parsed = JSON.parse(text) as CfEnvelope<T>;
  } catch {
    parsed = null;
  }
  if (!response.ok || !parsed?.success) {
    const detail =
      parsed?.errors?.map((e) => e.message).filter(Boolean).join("; ") ||
      text.slice(0, 200) ||
      `HTTP ${response.status}`;
    throw new Error(`Cloudflare API ${method} ${path} failed: ${detail}`);
  }
  return parsed.result ?? null;
}

async function createTunnel(
  cfg: CfConfig,
  tunnelName: string
): Promise<{ id: string; token: string }> {
  const result = await cfRequest<{ id?: string; token?: string }>(
    cfg,
    "POST",
    `/accounts/${cfg.accountId}/cfd_tunnel`,
    { name: tunnelName, config_src: "cloudflare" }
  );
  if (!result?.id) {
    throw new Error("Cloudflare API returned no tunnel id.");
  }
  const token = result.token || (await getTunnelToken(cfg, result.id));
  return { id: result.id, token };
}

async function getTunnelToken(cfg: CfConfig, tunnelId: string): Promise<string> {
  const token = await cfRequest<string>(
    cfg,
    "GET",
    `/accounts/${cfg.accountId}/cfd_tunnel/${tunnelId}/token`
  );
  if (typeof token !== "string" || !token) {
    throw new Error("Cloudflare API returned no tunnel token.");
  }
  return token;
}

async function configureTunnelIngress(
  cfg: CfConfig,
  tunnelId: string,
  hostname: string,
  port: number
): Promise<void> {
  await cfRequest(
    cfg,
    "PUT",
    `/accounts/${cfg.accountId}/cfd_tunnel/${tunnelId}/configurations`,
    {
      config: {
        ingress: [
          {
            hostname,
            service: `http://127.0.0.1:${port}`,
          },
          {
            service: "http_status:404",
          },
        ],
      },
    }
  );
}

async function ensureDnsRecord(
  cfg: CfConfig,
  hostname: string,
  tunnelId: string,
  existingRecordId: string | null
): Promise<string> {
  const payload = {
    type: "CNAME",
    name: hostname,
    content: `${tunnelId}.cfargotunnel.com`,
    proxied: true,
    ttl: 1,
    comment: "agentZ Cloud Relay",
  };
  if (existingRecordId) {
    try {
      const updated = await cfRequest<{ id?: string }>(
        cfg,
        "PUT",
        `/zones/${cfg.zoneId}/dns_records/${existingRecordId}`,
        payload
      );
      if (updated?.id) return updated.id;
    } catch {
      // Record may have been removed externally; fall through and recreate it.
    }
  }
  // Check if a record for this hostname already exists before inserting.
  const listed = await cfRequest<Array<{ id: string }>>(
    cfg,
    "GET",
    `/zones/${cfg.zoneId}/dns_records?type=CNAME&name=${encodeURIComponent(hostname)}`
  );
  if (listed && listed.length > 0 && listed[0].id) {
    const updated = await cfRequest<{ id?: string }>(
      cfg,
      "PUT",
      `/zones/${cfg.zoneId}/dns_records/${listed[0].id}`,
      payload
    );
    return updated?.id || listed[0].id;
  }
  const created = await cfRequest<{ id?: string }>(
    cfg,
    "POST",
    `/zones/${cfg.zoneId}/dns_records`,
    payload
  );
  if (!created?.id) {
    throw new Error("Cloudflare API returned no DNS record id.");
  }
  return created.id;
}

async function teardownCloudflareResources(
  cfg: CfConfig,
  tunnelId: string | null,
  dnsRecordId: string | null
): Promise<void> {
  if (dnsRecordId) {
    await cfRequest(cfg, "DELETE", `/zones/${cfg.zoneId}/dns_records/${dnsRecordId}`, undefined, true);
  }
  if (tunnelId) {
    await cfRequest(
      cfg,
      "DELETE",
      `/accounts/${cfg.accountId}/cfd_tunnel/${tunnelId}?cascade=true`,
      undefined,
      true
    );
  }
}

function validateMachineId(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return MACHINE_ID_RE.test(trimmed) ? trimmed : null;
}

function validatePort(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isInteger(raw)) return null;
  if (raw < 1 || raw > 65535) return null;
  return raw;
}

export async function handleRelayApi(
  request: Request,
  env: Env,
  session: SessionRow
): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method;

  if (path === "/api/relay/tunnels" && method === "GET") {
    const now = nowSecs();
    const { results } = await env.DB.prepare(
      "SELECT machine_id, hostname, name, tunnel_id, created_at, last_seen_at, reclaimed_at " +
        "FROM relay_tunnels WHERE user_id = ? ORDER BY last_seen_at DESC"
    )
      .bind(session.user_id)
      .all<RelayTunnelRow>();

    return jsonResponse({
      configured: loadCfConfig(env) !== null,
      tunnels: results.map((row) => ({
        machine_id: row.machine_id,
        hostname: row.hostname,
        name: row.name,
        online: row.tunnel_id !== null && now - row.last_seen_at <= ONLINE_WINDOW_SECS,
        created_at: row.created_at,
        last_seen_at: row.last_seen_at,
      })),
    });
  }

  if (path === "/api/relay/tunnels/ensure" && method === "POST") {
    const cfg = loadCfConfig(env);
    if (!cfg) {
      return errorResponse(
        503,
        "Cloud Relay is not configured on this server (CF_API_TOKEN, CF_ACCOUNT_ID, CF_ZONE_ID)."
      );
    }
    const body = await readJson<{ machine_id?: unknown; name?: unknown; port?: unknown }>(request);
    const machineId = validateMachineId(body?.machine_id);
    const port = validatePort(body?.port);
    if (!machineId || !port) {
      return errorResponse(400, "Valid machine_id and local port are required.");
    }
    const name =
      (typeof body?.name === "string" ? body.name.trim() : "").slice(0, 80) || "agentZ machine";

    const existing = await env.DB.prepare("SELECT * FROM relay_tunnels WHERE machine_id = ?")
      .bind(machineId)
      .first<RelayTunnelRow>();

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

    const now = nowSecs();
    const label = await deriveRelayLabel(session.user_id, machineId);
    const hostname = existing?.hostname || `${label}.${cfg.domain}`;

    // Reuse existing live tunnel when present; fall back to recreating if Cloudflare dropped it.
    if (existing?.tunnel_id) {
      try {
        if (existing.origin_port !== port) {
          await configureTunnelIngress(cfg, existing.tunnel_id, hostname, port);
        }
        const tunnelToken = await getTunnelToken(cfg, existing.tunnel_id);
        await env.DB.prepare(
          "UPDATE relay_tunnels SET name = ?, origin_port = ?, last_seen_at = ?, reclaimed_at = NULL WHERE machine_id = ?"
        )
          .bind(name, port, now, machineId)
          .run();
        return jsonResponse({
          machine_id: machineId,
          hostname,
          tunnel_id: existing.tunnel_id,
          tunnel_token: tunnelToken,
          generation: existing.generation,
        });
      } catch {
        // Tunnel disappeared externally; clean up any stale DNS and recreate below.
        await teardownCloudflareResources(cfg, existing.tunnel_id, existing.dns_record_id).catch(
          () => {}
        );
      }
    }

    const nextGeneration = (existing?.generation ?? 0) + 1;
    const tunnelName = `agentz-${label}-g${nextGeneration}`;
    let tunnel: { id: string; token: string } | null = null;
    let dnsRecordId: string | null = null;
    try {
      tunnel = await createTunnel(cfg, tunnelName);
      await configureTunnelIngress(cfg, tunnel.id, hostname, port);
      dnsRecordId = await ensureDnsRecord(cfg, hostname, tunnel.id, existing?.dns_record_id ?? null);
    } catch (error) {
      if (tunnel) {
        await teardownCloudflareResources(cfg, tunnel.id, dnsRecordId).catch(() => {});
      }
      const message = error instanceof Error ? error.message : "Failed to provision tunnel.";
      return errorResponse(502, message);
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
        .bind(
          machineId,
          session.user_id,
          hostname,
          name,
          tunnel.id,
          dnsRecordId,
          port,
          nextGeneration,
          now,
          now
        )
        .run();
    }

    return jsonResponse({
      machine_id: machineId,
      hostname,
      tunnel_id: tunnel.id,
      tunnel_token: tunnel.token,
      generation: nextGeneration,
    });
  }

  if (path.startsWith("/api/relay/tunnels/") && path.endsWith("/heartbeat") && method === "POST") {
    const machineId = decodeURIComponent(
      path.slice("/api/relay/tunnels/".length, -"/heartbeat".length)
    );
    if (!validateMachineId(machineId)) {
      return errorResponse(400, "Valid machine_id is required.");
    }
    const existing = await env.DB.prepare(
      "SELECT * FROM relay_tunnels WHERE machine_id = ? AND user_id = ?"
    )
      .bind(machineId, session.user_id)
      .first<RelayTunnelRow>();
    if (!existing) {
      return errorResponse(404, "Machine is not linked to this account.");
    }
    if (!existing.tunnel_id) {
      return errorResponse(410, "Tunnel was reclaimed while offline.", { reclaimed: true });
    }
    const body = await readJson<{ port?: unknown; name?: unknown }>(request);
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
    await env.DB.prepare(
      "UPDATE relay_tunnels SET name = ?, origin_port = ?, last_seen_at = ? WHERE machine_id = ?"
    )
      .bind(name, port ?? existing.origin_port, now, machineId)
      .run();

    return jsonResponse({ ok: true, hostname: existing.hostname });
  }

  if (path.startsWith("/api/relay/tunnels/") && method === "DELETE") {
    const machineId = decodeURIComponent(path.slice("/api/relay/tunnels/".length));
    if (!validateMachineId(machineId)) {
      return errorResponse(400, "Valid machine_id is required.");
    }
    const existing = await env.DB.prepare(
      "SELECT * FROM relay_tunnels WHERE machine_id = ? AND user_id = ?"
    )
      .bind(machineId, session.user_id)
      .first<RelayTunnelRow>();
    if (!existing) {
      return jsonResponse({ ok: true });
    }
    const cfg = loadCfConfig(env);
    if (cfg) {
      await teardownCloudflareResources(cfg, existing.tunnel_id, existing.dns_record_id).catch(
        () => {}
      );
    }
    await env.DB.prepare("DELETE FROM relay_tunnels WHERE machine_id = ? AND user_id = ?")
      .bind(machineId, session.user_id)
      .run();
    return jsonResponse({ ok: true });
  }

  return errorResponse(404, "Not found.");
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
      await teardownCloudflareResources(cfg, row.tunnel_id, row.dns_record_id).catch(() => {});
    }
  }
  await env.DB.prepare("DELETE FROM relay_tunnels WHERE user_id = ?").bind(userId).run();
}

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
      await env.DB.prepare(
        "UPDATE relay_tunnels SET tunnel_id = NULL, dns_record_id = NULL, reclaimed_at = ? " +
          "WHERE machine_id = ? AND last_seen_at < ?"
      )
        .bind(now, row.machine_id, cutoff)
        .run();
      reclaimed += 1;
    } catch {
      // Leave row intact so the next scheduled sweep retries cleanly.
    }
  }
  return reclaimed;
}
