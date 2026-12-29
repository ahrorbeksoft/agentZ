// Shared by the Worker's tests: a D1 stand-in on Node's SQLite with every migration applied,
// an environment, and a fake Cloudflare API for Cloud Relay.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import worker from "./index.ts";

const MIGRATIONS = fs
  .readdirSync(path.join(import.meta.dirname, "../migrations"))
  .filter((file) => file.endsWith(".sql"))
  .sort();

// Minimal D1 adapter backed by Node's built-in SQLite for deterministic local tests.
export function createTestDb() {
  const sqlite = new DatabaseSync(":memory:");
  for (const file of MIGRATIONS) {
    const migration = fs.readFileSync(
      path.join(import.meta.dirname, "../migrations", file),
      "utf8"
    );
    sqlite.exec(migration);
  }

  function prepare(query) {
    let params = [];
    const stmt = {
      bind(...values) {
        params = values;
        return stmt;
      },
      async first(colName) {
        const row = sqlite.prepare(query).get(...params);
        if (!row) return null;
        return colName ? row[colName] : { ...row };
      },
      async all() {
        const rows = sqlite.prepare(query).all(...params).map((r) => ({ ...r }));
        return { results: rows };
      },
      async run() {
        const info = sqlite.prepare(query).run(...params);
        return { success: true, meta: { changes: Number(info.changes ?? 0) } };
      },
      _execSync() {
        return sqlite.prepare(query).run(...params);
      },
    };
    return stmt;
  }

  return {
    prepare,
    async batch(statements) {
      sqlite.exec("BEGIN");
      try {
        const out = [];
        for (const s of statements) {
          const info = s._execSync();
          out.push({ success: true, meta: { changes: Number(info.changes ?? 0) } });
        }
        sqlite.exec("COMMIT");
        return out;
      } catch (err) {
        sqlite.exec("ROLLBACK");
        throw err;
      }
    },
  };
}

export function makeEnv(overrides = {}) {
  return {
    DB: createTestDb(),
    PRELOGIN_PEPPER: "test-pepper",
    INVITE_CODES: "alpha-invite",
    ASSETS: {
      async fetch(req) {
        return new Response(`asset:${new URL(req.url).pathname}`, { status: 200 });
      },
    },
    ...overrides,
  };
}

export function b64Bytes(len, fill) {
  return Buffer.alloc(len, fill).toString("base64");
}

export async function api(env, method, pathname, body, headers = {}) {
  const req = new Request(`https://agent.1lc.uz${pathname}`, {
    method,
    headers: {
      "Content-Type": "application/json",
      "CF-Connecting-IP": "198.51.100.7",
      ...headers,
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const res = await worker.fetch(req, env);
  const text = await res.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    json = text;
  }
  return { status: res.status, headers: res.headers, json };
}

/** A fresh Ed25519 signing key in the form `RELAY_SIGNING_KEY` takes, and its public half. */
export function relaySigningKey() {
  const { privateKey, publicKey } = crypto.generateKeyPairSync("ed25519");
  return {
    secret: privateKey.export({ type: "pkcs8", format: "der" }).toString("base64"),
    publicKey,
  };
}

/** Registers `username` (remembered) and returns its session's Authorization header. */
export async function registered(env, username, fill = 1) {
  const reg = await api(env, "POST", "/api/auth/register", {
    username,
    invite_code: "alpha-invite",
    client_salt: b64Bytes(16, fill),
    kdf_iterations: 200000,
    auth_key: b64Bytes(32, fill + 1),
  });
  if (reg.status !== 201) throw new Error(`registering ${username}: ${reg.status}`);
  return { reg, auth: { Authorization: `Bearer ${reg.json.session_token}` } };
}

/**
 * Stands in for Cloudflare's API (tunnels and DNS records of account `acc-1` and zone `zone-1`)
 * until `restore()`. While `failing` is set, the calls it says yes to (their method and path)
 * answer 503.
 */
export function mockCloudflare() {
  const tunnels = new Map();
  const dns = new Map();
  let nextTunnel = 1;
  let nextDns = 1;
  const originalFetch = globalThis.fetch;
  const cloudflare = {
    tunnels,
    dns,
    failing: null,
    restore() {
      globalThis.fetch = originalFetch;
    },
  };
  const ok = (result) => new Response(JSON.stringify({ success: true, result }), { status: 200 });
  const missing = () => new Response(JSON.stringify({ success: false }), { status: 404 });
  globalThis.fetch = async (input, init = {}) => {
    const url = new URL(typeof input === "string" ? input : input.url);
    const method = init.method || "GET";
    const body = init.body ? JSON.parse(String(init.body)) : undefined;
    const pathname = url.pathname;

    if (cloudflare.failing?.(method, pathname)) {
      return new Response("Service Unavailable", { status: 503 });
    }
    if (pathname === "/client/v4/accounts/acc-1/cfd_tunnel" && method === "POST") {
      if (Array.from(tunnels.values()).some((t) => t.name === body.name && !t.deleted_at)) {
        const errors = [{ code: 1013, message: "You already have a tunnel with this name" }];
        return new Response(JSON.stringify({ success: false, errors }), { status: 409 });
      }
      const id = `tun-${nextTunnel++}`;
      tunnels.set(id, { id, name: body.name, token: `tok-${id}`, ingress: null });
      return ok({ id, token: `tok-${id}` });
    }
    const tokenMatch = pathname.match(/^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)\/token$/);
    if (tokenMatch && method === "GET") {
      const tunnel = tunnels.get(tokenMatch[1]);
      return tunnel ? ok(tunnel.token) : missing();
    }
    const configMatch = pathname.match(
      /^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)\/configurations$/
    );
    if (configMatch && method === "PUT") {
      const tunnel = tunnels.get(configMatch[1]);
      if (!tunnel) return missing();
      tunnel.ingress = body.config.ingress;
      return ok({});
    }
    const tunnelMatch = pathname.match(/^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)$/);
    if (tunnelMatch && method === "GET") {
      const tunnel = tunnels.get(tunnelMatch[1]);
      return tunnel ? ok({ id: tunnel.id, deleted_at: tunnel.deleted_at ?? null }) : missing();
    }
    if (tunnelMatch && method === "DELETE") {
      tunnels.delete(tunnelMatch[1]);
      return ok({});
    }
    if (pathname === "/client/v4/zones/zone-1/dns_records" && method === "GET") {
      const name = url.searchParams.get("name");
      return ok(Array.from(dns.values()).filter((record) => record.name === name));
    }
    if (pathname === "/client/v4/zones/zone-1/dns_records" && method === "POST") {
      const id = `dns-${nextDns++}`;
      dns.set(id, { id, ...body });
      return ok({ id });
    }
    const dnsMatch = pathname.match(/^\/client\/v4\/zones\/zone-1\/dns_records\/([^/]+)$/);
    if (dnsMatch && method === "PUT") {
      if (!dns.has(dnsMatch[1])) return missing();
      dns.set(dnsMatch[1], { id: dnsMatch[1], ...body });
      return ok({ id: dnsMatch[1] });
    }
    if (dnsMatch && method === "DELETE") {
      dns.delete(dnsMatch[1]);
      return ok({});
    }
    return new Response(
      JSON.stringify({ success: false, errors: [{ message: `unhandled ${method} ${pathname}` }] }),
      { status: 404 }
    );
  };
  return cloudflare;
}

/** The environment Cloud Relay's tests run in, with a signing key unless `signing` is false. */
export function relayEnv(overrides = {}, signing = true) {
  const key = relaySigningKey();
  const env = makeEnv({
    CF_API_TOKEN: "cf-secret",
    CF_ACCOUNT_ID: "acc-1",
    CF_ZONE_ID: "zone-1",
    CF_API_BASE_URL: "https://cf.test/client/v4",
    RELAY_DOMAIN: "1lc.uz",
    ...(signing ? { RELAY_SIGNING_KEY: key.secret } : {}),
    ...overrides,
  });
  return { env, publicKey: key.publicKey };
}
