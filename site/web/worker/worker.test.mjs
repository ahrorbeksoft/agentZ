import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import worker from "./index.ts";

// Minimal D1 adapter backed by Node's built-in SQLite for deterministic local tests.
function createTestDb() {
  const sqlite = new DatabaseSync(":memory:");
  for (const file of ["0001_accounts.sql", "0002_invites.sql"]) {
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
