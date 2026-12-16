import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import worker from "./index.ts";

// Minimal D1 adapter backed by Node's built-in SQLite for deterministic local tests.
function createTestDb() {
  const sqlite = new DatabaseSync(":memory:");
  for (const file of ["0001_accounts.sql", "0002_invites.sql", "0003_relay.sql", "0004_session_lifetime.sql"]) {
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

function makeEnv(overrides = {}) {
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

function b64Bytes(len, fill) {
  return Buffer.alloc(len, fill).toString("base64");
}

async function api(env, method, pathname, body, headers = {}) {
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

test("non-API paths pass through to static assets", async () => {
  const env = makeEnv();
  const res = await worker.fetch(new Request("https://agent.1lc.uz/pair#host/secret"), env);
  assert.equal(res.status, 200);
  assert.equal(await res.text(), "asset:/pair");
});

test("register, prelogin, login, encrypted vault sync, conflicts, sessions, password rotation, and delete", async () => {
  const env = makeEnv();
  const salt1 = b64Bytes(16, 1);
  const authKey1 = b64Bytes(32, 2);

  // Register requires a valid invite code
  const noInvite = await api(env, "POST", "/api/auth/register", {
    username: "ahrorbek",
    client_salt: salt1,
    kdf_iterations: 200000,
    auth_key: authKey1,
  });
  assert.equal(noInvite.status, 403);

  const badInvite = await api(env, "POST", "/api/auth/register", {
    username: "ahrorbek",
    invite_code: "wrong-code",
    client_salt: salt1,
    kdf_iterations: 200000,
    auth_key: authKey1,
  });
  assert.equal(badInvite.status, 403);

  // Register
  const reg = await api(env, "POST", "/api/auth/register", {
    username: "ahrorbek",
    invite_code: "alpha-invite",
    client_salt: salt1,
    kdf_iterations: 200000,
    auth_key: authKey1,
    device_name: "This Mac",
    device_kind: "desktop",
  });
  assert.equal(reg.status, 201);
  assert.equal(reg.json.user.username, "ahrorbek");
  assert.ok(reg.json.session_token);
  assert.match(reg.headers.get("set-cookie") || "", /agentz_session=.*; Path=\/api; HttpOnly; SameSite=Lax/);

  // Duplicate username rejected case-insensitively
  const dup = await api(env, "POST", "/api/auth/register", {
    username: "Ahrorbek",
    invite_code: "alpha-invite",
    client_salt: salt1,
    kdf_iterations: 200000,
    auth_key: authKey1,
  });
  assert.equal(dup.status, 409);

  // Prelogin returns real salt for existing user and deterministic dummy salt for unknown user
  const pre = await api(env, "POST", "/api/auth/prelogin", { username: "ahrorbek" });
  assert.equal(pre.status, 200);
  assert.equal(pre.json.client_salt, salt1);
  assert.equal(pre.json.kdf_iterations, 200000);

  const preMissing1 = await api(env, "POST", "/api/auth/prelogin", { username: "ghost_user" });
  const preMissing2 = await api(env, "POST", "/api/auth/prelogin", { username: "ghost_user" });
  assert.equal(preMissing1.status, 200);
  assert.equal(preMissing1.json.client_salt, preMissing2.json.client_salt);

  // Wrong password rejected
  const badLogin = await api(env, "POST", "/api/auth/login", {
    username: "ahrorbek",
    auth_key: b64Bytes(32, 9),
  });
  assert.equal(badLogin.status, 401);

  // Second device login
  const login2 = await api(env, "POST", "/api/auth/login", {
    username: "ahrorbek",
    auth_key: authKey1,
    device_name: "Chrome on macOS",
    device_kind: "browser",
  });
  assert.equal(login2.status, 200);

  const macAuth = { Authorization: `Bearer ${reg.json.session_token}` };
  const webAuth = { Authorization: `Bearer ${login2.json.session_token}` };

  // Empty vault initially
  const emptyVault = await api(env, "GET", "/api/sync/vault", undefined, macAuth);
  assert.equal(emptyVault.status, 200);
  assert.equal(emptyVault.json.revision, 0);
  assert.equal(emptyVault.json.ciphertext, null);

  // First push succeeds (revision 0 -> 1)
  const put1 = await api(
    env,
    "PUT",
    "/api/sync/vault",
    { expected_revision: 0, nonce: b64Bytes(12, 3), ciphertext: "ZW5jcnlwdGVkLTE=" },
    macAuth
  );
  assert.equal(put1.status, 200);
  assert.equal(put1.json.revision, 1);

  // Stale push from second device gets 409 with latest encrypted blob
  const conflict = await api(
    env,
    "PUT",
    "/api/sync/vault",
    { expected_revision: 0, nonce: b64Bytes(12, 4), ciphertext: "c3RhbGU=" },
    webAuth
  );
  assert.equal(conflict.status, 409);
  assert.equal(conflict.json.revision, 1);
  assert.equal(conflict.json.ciphertext, "ZW5jcnlwdGVkLTE=");

  // Updated push from second device succeeds (revision 1 -> 2)
  const put2 = await api(
    env,
    "PUT",
    "/api/sync/vault",
    { expected_revision: 1, nonce: b64Bytes(12, 5), ciphertext: "ZW5jcnlwdGVkLTI=" },
    webAuth
  );
  assert.equal(put2.status, 200);
  assert.equal(put2.json.revision, 2);

  // Sessions list shows both devices
  const sessions = await api(env, "GET", "/api/auth/sessions", undefined, macAuth);
  assert.equal(sessions.status, 200);
  assert.equal(sessions.json.sessions.length, 2);
  assert.equal(sessions.json.sessions.filter((s) => s.current).length, 1);

  // Rotate password + re-encrypted vault; revokes other sessions
  const salt2 = b64Bytes(16, 6);
  const authKey2 = b64Bytes(32, 7);
  const rotated = await api(
    env,
    "POST",
    "/api/auth/password",
    {
      current_auth_key: authKey1,
      new_client_salt: salt2,
      new_kdf_iterations: 200000,
      new_auth_key: authKey2,
      vault: {
        expected_revision: 2,
        nonce: b64Bytes(12, 8),
        ciphertext: "cmUtZW5jcnlwdGVk",
      },
    },
    macAuth
  );
  assert.equal(rotated.status, 200);
  assert.equal(rotated.json.vault_revision, 3);

  // Second device session was revoked on password change
  const webMe = await api(env, "GET", "/api/auth/me", undefined, webAuth);
  assert.equal(webMe.status, 401);

  // Delete account cascades cleanly
  const deleted = await api(env, "DELETE", "/api/auth/account", { auth_key: authKey2 }, macAuth);
  assert.equal(deleted.status, 200);

  const afterDelete = await api(env, "GET", "/api/auth/me", undefined, macAuth);
  assert.equal(afterDelete.status, 401);
});

test("signed-in sessions: listed with their times, ended from another device, and no cookie without Remember me", async () => {
  const env = makeEnv();
  const authKey = b64Bytes(32, 2);
  const reg = await api(env, "POST", "/api/auth/register", {
    username: "cafe_user",
    invite_code: "alpha-invite",
    client_salt: b64Bytes(16, 1),
    kdf_iterations: 200000,
    auth_key: authKey,
    device_name: "Home Mac",
    device_kind: "desktop",
    remember: true,
  });
  assert.equal(reg.status, 201);
  assert.match(reg.headers.get("set-cookie") || "", /agentz_session=/);

  // A public computer's browser signs in without Remember me: no cookie outlives the tab.
  const cafe = await api(env, "POST", "/api/auth/login", {
    username: "cafe_user",
    auth_key: authKey,
    device_name: "Chrome on Windows",
    device_kind: "browser",
    remember: false,
  });
  assert.equal(cafe.status, 200);
  assert.equal(cafe.headers.get("set-cookie"), null);

  // Its session ends after 2 hours unused and 12 hours at most; the Mac's slides for 30 days.
  const row = (id) =>
    env.DB.prepare("SELECT created_at, expires_at, remembered, ends_at FROM sessions WHERE id = ?")
      .bind(id)
      .first();
  const cafeRow = await row(cafe.json.session_id);
  assert.equal(cafeRow.remembered, 0);
  assert.equal(cafeRow.expires_at - cafeRow.created_at, 2 * 60 * 60);
  assert.equal(cafeRow.ends_at - cafeRow.created_at, 12 * 60 * 60);
  const homeRow = await row(reg.json.session_id);
  assert.equal(homeRow.remembered, 1);
  assert.equal(homeRow.ends_at, null);
  assert.equal(homeRow.expires_at - homeRow.created_at, 30 * 24 * 60 * 60);

  // Another user's session, which the first user's End can't reach.
  const other = await api(env, "POST", "/api/auth/register", {
    username: "someone_else",
    invite_code: "alpha-invite",
    client_salt: b64Bytes(16, 3),
    kdf_iterations: 200000,
    auth_key: b64Bytes(32, 4),
    device_name: "Other Mac",
    device_kind: "desktop",
  });
  assert.equal(other.status, 201);

  const homeAuth = { Authorization: `Bearer ${reg.json.session_token}` };
  const cafeAuth = { Authorization: `Bearer ${cafe.json.session_token}` };
  const otherAuth = { Authorization: `Bearer ${other.json.session_token}` };

  const listed = await api(env, "GET", "/api/auth/sessions", undefined, homeAuth);
  assert.equal(listed.status, 200);
  const byName = Object.fromEntries(listed.json.sessions.map((s) => [s.device_name, s]));
  assert.deepEqual(Object.keys(byName).sort(), ["Chrome on Windows", "Home Mac"]);
  assert.equal(byName["Home Mac"].current, true);
  assert.equal(byName["Home Mac"].device_kind, "desktop");
  assert.equal(byName["Chrome on Windows"].current, false);
  assert.equal(byName["Chrome on Windows"].device_kind, "browser");
  assert.equal(byName["Chrome on Windows"].id, cafe.json.session_id);
  for (const session of listed.json.sessions) {
    assert.equal(typeof session.created_at, "number");
    assert.equal(typeof session.last_seen_at, "number");
    assert.ok(session.last_seen_at >= session.created_at);
  }

  // Used near its hard end, it doesn't slide past it; once expired it's refused.
  const now = Math.floor(Date.now() / 1000);
  await env.DB.prepare("UPDATE sessions SET last_seen_at = ?, ends_at = ? WHERE id = ?")
    .bind(now - 120, now + 30, cafe.json.session_id)
    .run();
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, cafeAuth)).status, 200);
  assert.equal((await row(cafe.json.session_id)).expires_at, now + 30);
  await env.DB.prepare("UPDATE sessions SET expires_at = ? WHERE id = ?")
    .bind(now - 1, cafe.json.session_id)
    .run();
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, cafeAuth)).status, 401);
  await env.DB.prepare("UPDATE sessions SET expires_at = ?, ends_at = ? WHERE id = ?")
    .bind(now + 3600, now + 3600, cafe.json.session_id)
    .run();

  // The cafe browser sees itself as current.
  const fromCafe = await api(env, "GET", "/api/auth/sessions", undefined, cafeAuth);
  assert.equal(fromCafe.json.sessions.find((s) => s.current).device_name, "Chrome on Windows");

  // Someone else's End doesn't reach it.
  const foreign = await api(
    env,
    "DELETE",
    `/api/auth/sessions/${encodeURIComponent(cafe.json.session_id)}`,
    undefined,
    otherAuth
  );
  assert.equal(foreign.status, 200);
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, cafeAuth)).status, 200);

  // End from the Mac: the browser's next request fails with 401, which has it delete its data.
  const ended = await api(
    env,
    "DELETE",
    `/api/auth/sessions/${encodeURIComponent(cafe.json.session_id)}`,
    undefined,
    homeAuth
  );
  assert.equal(ended.status, 200);
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, cafeAuth)).status, 401);
  assert.equal((await api(env, "GET", "/api/auth/sessions", undefined, cafeAuth)).status, 401);

  const after = await api(env, "GET", "/api/auth/sessions", undefined, homeAuth);
  assert.deepEqual(
    after.json.sessions.map((s) => s.device_name),
    ["Home Mac"]
  );
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, otherAuth)).status, 200);
});

test("D1 invite_codes enforces max_uses and expiry", async () => {
  const env = makeEnv({ INVITE_CODES: undefined });
  const now = Math.floor(Date.now() / 1000);
  await env.DB.prepare(
    "INSERT INTO invite_codes (code, max_uses, uses, note, created_at, expires_at) VALUES (?, ?, 0, ?, ?, ?)"
  )
    .bind("one-shot-code", 1, "friend", now, now + 3600)
    .run();
  await env.DB.prepare(
    "INSERT INTO invite_codes (code, max_uses, uses, note, created_at, expires_at) VALUES (?, ?, 0, ?, ?, ?)"
  )
    .bind("expired-code", 5, "old", now - 7200, now - 60)
    .run();

  const salt = b64Bytes(16, 1);
  const authKey = b64Bytes(32, 2);

  // Expired invite rejected
  const expired = await api(env, "POST", "/api/auth/register", {
    username: "alice",
    invite_code: "expired-code",
    client_salt: salt,
    kdf_iterations: 200000,
    auth_key: authKey,
  });
  assert.equal(expired.status, 403);

  // Single-use invite succeeds once
  const first = await api(env, "POST", "/api/auth/register", {
    username: "alice",
    invite_code: "one-shot-code",
    client_salt: salt,
    kdf_iterations: 200000,
    auth_key: authKey,
  });
  assert.equal(first.status, 201);

  // Exhausted single-use invite rejected on second user
  const second = await api(env, "POST", "/api/auth/register", {
    username: "bob_user",
    invite_code: "one-shot-code",
    client_salt: salt,
    kdf_iterations: 200000,
    auth_key: authKey,
  });
  assert.equal(second.status, 403);
});

test("relay tunnel ensure, port update, heartbeat, idle reclaim, reprovision, and delete", async () => {
  const cfTunnels = new Map();
  const cfDns = new Map();
  let nextTunnelNum = 1;
  let nextDnsNum = 1;

  const originalFetch = globalThis.fetch;
  globalThis.fetch = async (input, init = {}) => {
    const url = new URL(typeof input === "string" ? input : input.url);
    const method = init.method || "GET";
    const body = init.body ? JSON.parse(String(init.body)) : undefined;

    if (url.pathname === "/client/v4/accounts/acc-1/cfd_tunnel" && method === "POST") {
      const id = `tun-${nextTunnelNum++}`;
      const token = `tok-${id}`;
      cfTunnels.set(id, { id, name: body.name, token, ingress: null });
      return new Response(JSON.stringify({ success: true, result: { id, token } }), { status: 200 });
    }
    const tokenMatch = url.pathname.match(/^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)\/token$/);
    if (tokenMatch && method === "GET") {
      const tun = cfTunnels.get(tokenMatch[1]);
      if (!tun) return new Response(JSON.stringify({ success: false }), { status: 404 });
      return new Response(JSON.stringify({ success: true, result: tun.token }), { status: 200 });
    }
    const cfgMatch = url.pathname.match(/^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)\/configurations$/);
    if (cfgMatch && method === "PUT") {
      const tun = cfTunnels.get(cfgMatch[1]);
      if (!tun) return new Response(JSON.stringify({ success: false }), { status: 404 });
      tun.ingress = body.config.ingress;
      return new Response(JSON.stringify({ success: true, result: {} }), { status: 200 });
    }
    const delTunMatch = url.pathname.match(/^\/client\/v4\/accounts\/acc-1\/cfd_tunnel\/([^/]+)$/);
    if (delTunMatch && method === "DELETE") {
      cfTunnels.delete(delTunMatch[1]);
      return new Response(JSON.stringify({ success: true, result: {} }), { status: 200 });
    }
    if (url.pathname === "/client/v4/zones/zone-1/dns_records" && method === "GET") {
      const name = url.searchParams.get("name");
      const matches = Array.from(cfDns.values()).filter((r) => r.name === name);
      return new Response(JSON.stringify({ success: true, result: matches }), { status: 200 });
    }
    if (url.pathname === "/client/v4/zones/zone-1/dns_records" && method === "POST") {
      const id = `dns-${nextDnsNum++}`;
      cfDns.set(id, { id, ...body });
      return new Response(JSON.stringify({ success: true, result: { id } }), { status: 200 });
    }
    const dnsMatch = url.pathname.match(/^\/client\/v4\/zones\/zone-1\/dns_records\/([^/]+)$/);
    if (dnsMatch && method === "PUT") {
      cfDns.set(dnsMatch[1], { id: dnsMatch[1], ...body });
      return new Response(JSON.stringify({ success: true, result: { id: dnsMatch[1] } }), { status: 200 });
    }
    if (dnsMatch && method === "DELETE") {
      cfDns.delete(dnsMatch[1]);
      return new Response(JSON.stringify({ success: true, result: {} }), { status: 200 });
    }
    return new Response(JSON.stringify({ success: false, errors: [{ message: `unhandled ${method} ${url.pathname}` }] }), { status: 404 });
  };

  try {
    const env = makeEnv({
      CF_API_TOKEN: "cf-secret",
      CF_ACCOUNT_ID: "acc-1",
      CF_ZONE_ID: "zone-1",
      CF_API_BASE_URL: "https://cf.test/client/v4",
      RELAY_DOMAIN: "1lc.uz",
      RELAY_IDLE_RECLAIM_SECS: "60",
    });

    const reg = await api(env, "POST", "/api/auth/register", {
      username: "relay_owner",
      invite_code: "alpha-invite",
      client_salt: b64Bytes(16, 1),
      kdf_iterations: 200000,
      auth_key: b64Bytes(32, 2),
    });
    assert.equal(reg.status, 201);
    const auth = { Authorization: `Bearer ${reg.json.session_token}` };

    // Provision tunnel for machine-1 on port 7400
    const ensured = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "MacBook", port: 7400 },
      auth
    );
    assert.equal(ensured.status, 200);
    assert.match(ensured.json.hostname, /^t-[0-9a-f]{12}\.1lc\.uz$/);
    assert.equal(ensured.json.tunnel_id, "tun-1");
    assert.equal(ensured.json.tunnel_token, "tok-tun-1");
    assert.equal(cfTunnels.get("tun-1").ingress[0].service, "http://127.0.0.1:7400");
    assert.equal(cfDns.size, 1);

    // Heartbeat with updated port updates ingress
    const hb = await api(
      env,
      "POST",
      "/api/relay/tunnels/mac-1234/heartbeat",
      { port: 7401 },
      auth
    );
    assert.equal(hb.status, 200);
    assert.equal(cfTunnels.get("tun-1").ingress[0].service, "http://127.0.0.1:7401");

    // List shows online tunnel
    const list = await api(env, "GET", "/api/relay/tunnels", undefined, auth);
    assert.equal(list.status, 200);
    assert.equal(list.json.configured, true);
    assert.equal(list.json.tunnels.length, 1);
    assert.equal(list.json.tunnels[0].online, true);

    // Simulate idle timeout and run scheduled reaper
    await env.DB.prepare("UPDATE relay_tunnels SET last_seen_at = last_seen_at - 300 WHERE machine_id = ?")
      .bind("mac-1234")
      .run();
    await worker.scheduled({}, env);
    assert.equal(cfTunnels.size, 0);
    assert.equal(cfDns.size, 0);

    // Heartbeat after reclaim returns 410 so server reprovisions
    const hbAfterReclaim = await api(
      env,
      "POST",
      "/api/relay/tunnels/mac-1234/heartbeat",
      { port: 7401 },
      auth
    );
    assert.equal(hbAfterReclaim.status, 410);
    assert.equal(hbAfterReclaim.json.reclaimed, true);

    // Ensure reprovisions with the exact same hostname and bumped generation
    const reprovisioned = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "MacBook", port: 7401 },
      auth
    );
    assert.equal(reprovisioned.status, 200);
    assert.equal(reprovisioned.json.hostname, ensured.json.hostname);
    assert.equal(reprovisioned.json.tunnel_id, "tun-2");
    assert.equal(reprovisioned.json.generation, 2);

    // Another user cannot hijack the same machine_id
    const reg2 = await api(env, "POST", "/api/auth/register", {
      username: "other_user",
      invite_code: "alpha-invite",
      client_salt: b64Bytes(16, 3),
      kdf_iterations: 200000,
      auth_key: b64Bytes(32, 4),
    });
    const hijack = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "Evil", port: 7400 },
      { Authorization: `Bearer ${reg2.json.session_token}` }
    );
    assert.equal(hijack.status, 409);

    // Delete unlinks and removes CF tunnel + DNS record
    const deleted = await api(env, "DELETE", "/api/relay/tunnels/mac-1234", undefined, auth);
    assert.equal(deleted.status, 200);
    assert.equal(cfTunnels.size, 0);
    assert.equal(cfDns.size, 0);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
