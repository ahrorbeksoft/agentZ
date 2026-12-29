// Cloud Relay's Cloudflare API calls (relay.ts): a remotely managed Cloudflare Tunnel per linked
// machine, pointing at `http://127.0.0.1:<port>` on it, and a proxied single-level CNAME
// `<label>.1lc.uz` (covered by the free plan's Universal SSL) in front of it.

import type { Env } from "./index.ts";

const DEFAULT_RELAY_DOMAIN = "1lc.uz";
const DEFAULT_MAX_TUNNELS_PER_USER = 5;
/**
 * How long a linked machine may stay away before its tunnel and DNS record are reclaimed. A
 * machine keeps its name while it's linked, so one that slept overnight or over a weekend comes
 * back under a record that never went away: a name deleted and made again can stay cached as
 * missing (NXDOMAIN) on a cafe's resolver for minutes. A week keeps the free plan's DNS record
 * count (200 for a new zone) bounded by machines in use, at 5 per account.
 */
const DEFAULT_IDLE_RECLAIM_SECS = 7 * 24 * 60 * 60;
const DEFAULT_CF_API_BASE = "https://api.cloudflare.com/client/v4";

const encoder = new TextEncoder();

export interface CfConfig {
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

function parsePositiveInt(raw: string | undefined, fallback: number): number {
  if (!raw) return fallback;
  const parsed = Number.parseInt(raw, 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

export function loadCfConfig(env: Env): CfConfig | null {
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

export async function deriveRelayLabel(userId: string, machineId: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    encoder.encode(`agentz-relay-v1:${userId}:${machineId}`)
  );
  const hex = Array.from(new Uint8Array(digest).slice(0, 6))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  return `t-${hex}`;
}

/** Whether Cloudflare still has a tunnel. A deleted one may still be answered, marked so. */
export async function tunnelExists(cfg: CfConfig, tunnelId: string): Promise<boolean> {
  const tunnel = await cfRequest<{ deleted_at?: string | null }>(
    cfg,
    "GET",
    `/accounts/${cfg.accountId}/cfd_tunnel/${tunnelId}`,
    undefined,
    true
  );
  return tunnel !== null && !tunnel.deleted_at;
}

export async function cfRequest<T>(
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

export async function createTunnel(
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

export async function getTunnelToken(cfg: CfConfig, tunnelId: string): Promise<string> {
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

export async function configureTunnelIngress(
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

export async function ensureDnsRecord(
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

export async function teardownCloudflareResources(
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
