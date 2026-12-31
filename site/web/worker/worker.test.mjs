import test from "node:test";
import assert from "node:assert/strict";
import worker from "./index.ts";
import { api, b64Bytes, makeEnv, registered } from "./test_support.mjs";
// Cloud Relay's tests, connected apps' and telemetry's, run with these.
import "./apps_mcp.test.mjs";
import "./apps_oauth.test.mjs";
import "./relay.test.mjs";
import "./telemetry.test.mjs";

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

  // A device that holds the latest is only told so; one with any other gets it whole.
  const held = await api(env, "GET", "/api/sync/vault?known=1", undefined, macAuth);
  assert.equal(held.status, 200);
  assert.equal(held.json.revision, 1);
  assert.equal(held.json.ciphertext, null);
  for (const known of [0, 2]) {
    const other = await api(env, "GET", `/api/sync/vault?known=${known}`, undefined, macAuth);
    assert.equal(other.json.ciphertext, "ZW5jcnlwdGVkLTE=");
  }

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
  const webMe = await api(env, "GET", "/api/sync/vault", undefined, webAuth);
  assert.equal(webMe.status, 401);

  // Delete account cascades cleanly
  const deleted = await api(env, "DELETE", "/api/auth/account", { auth_key: authKey2 }, macAuth);
  assert.equal(deleted.status, 200);

  const afterDelete = await api(env, "GET", "/api/sync/vault", undefined, macAuth);
  assert.equal(afterDelete.status, 401);
});

test("signed-in sessions: listed with their times, ended from another device, and short without Remember me", async () => {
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

  // A public computer's browser signs in without Remember me.
  const cafe = await api(env, "POST", "/api/auth/login", {
    username: "cafe_user",
    auth_key: authKey,
    device_name: "Chrome on Windows",
    device_kind: "browser",
    remember: false,
  });
  assert.equal(cafe.status, 200);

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

test("a failing database answers in JSON, and never as a taken username", async () => {
  const env = makeEnv({ INVITE_CODES: undefined });
  const now = Math.floor(Date.now() / 1000);
  await env.DB.prepare(
    "INSERT INTO invite_codes (code, max_uses, uses, note, created_at, expires_at) VALUES (?, ?, 0, ?, ?, ?)"
  )
    .bind("one-shot-code", 1, "friend", now, now + 3600)
    .run();
  const register = () =>
    api(env, "POST", "/api/auth/register", {
      username: "alice",
      invite_code: "one-shot-code",
      client_salt: b64Bytes(16, 1),
      kdf_iterations: 200000,
      auth_key: b64Bytes(32, 2),
    });

  // D1 drops the connection as the user is written, or someone takes the name just before.
  const { prepare } = env.DB;
  const failInsert = (message) => {
    env.DB.prepare = (query) => {
      const statement = prepare(query);
      if (query.startsWith("INSERT INTO users")) {
        statement.run = async () => {
          throw new Error(message);
        };
      }
      return statement;
    };
  };
  const logged = console.error;
  console.error = () => {};
  try {
    failInsert("D1_ERROR: Network connection lost.");
    const failed = await register();
    assert.equal(failed.status, 500);
    assert.match(failed.json.error, /Try again in a few minutes/);
  } finally {
    console.error = logged;
  }
  failInsert("D1_ERROR: UNIQUE constraint failed: users.username_lower: SQLITE_CONSTRAINT");
  assert.equal((await register()).status, 409);

  // The invite, given back both times, still works.
  env.DB.prepare = prepare;
  assert.equal((await register()).status, 201);
});

test("prelogin's salt for a name nobody has can't be worked out from the source", async () => {
  // Two deployments without the secret: each made a pepper of its own.
  const salts = [];
  for (const env of [makeEnv({ PRELOGIN_PEPPER: undefined }), makeEnv({ PRELOGIN_PEPPER: undefined })]) {
    const asked = await api(env, "POST", "/api/auth/prelogin", { username: "ghost_user" });
    assert.equal(asked.status, 200);
    assert.equal(Buffer.from(asked.json.client_salt, "base64").length, 16);
    const again = await api(env, "POST", "/api/auth/prelogin", { username: "ghost_user" });
    assert.equal(again.json.client_salt, asked.json.client_salt);
    salts.push(asked.json.client_salt);
  }
  assert.notEqual(salts[0], salts[1]);
});

test("tries sent all at once count one by one, per address, until the window passes", async () => {
  const env = makeEnv();
  const signIns = (count, address = "198.51.100.7") =>
    Promise.all(
      Array.from({ length: count }, () =>
        api(env, "POST", "/api/auth/login", {}, { "CF-Connecting-IP": address })
      )
    );
  const refused = (answers) => answers.filter((answer) => answer.status === 429).length;

  assert.equal(refused(await signIns(40)), 15);
  assert.equal(refused(await signIns(1, "203.0.113.9")), 0);

  // A refused try doesn't put the end of the window off.
  await env.DB.prepare("UPDATE rate_limits SET window_start = window_start - 880").run();
  assert.equal(refused(await signIns(1)), 1);
  await env.DB.prepare("UPDATE rate_limits SET window_start = window_start - 40").run();
  assert.equal(refused(await signIns(26)), 1);

  const prelogins = await Promise.all(
    Array.from({ length: 61 }, () => api(env, "POST", "/api/auth/prelogin", { username: "someone" }))
  );
  assert.equal(refused(prelogins), 1);
});

test("the scheduled sweep deletes ended sessions and old tries, and keeps the rest", async () => {
  // Without Cloud Relay's configuration, which the sweep mustn't depend on.
  const env = makeEnv();
  const { reg, auth } = await registered(env, "sweeper");
  const now = Math.floor(Date.now() / 1000);
  const ended = await api(env, "POST", "/api/auth/login", { username: "sweeper", auth_key: b64Bytes(32, 2) });
  await env.DB.prepare("UPDATE sessions SET expires_at = ? WHERE id = ?")
    .bind(now - 1, ended.json.session_id)
    .run();
  // The login's try is older than any window; the registration's hour isn't over.
  await env.DB.prepare(
    "UPDATE rate_limits SET window_start = window_start - CASE WHEN bucket LIKE 'login:%' THEN 3600 ELSE 3000 END"
  ).run();

  await worker.scheduled({}, env);

  const sessions = await env.DB.prepare("SELECT id FROM sessions").all();
  assert.deepEqual(sessions.results, [{ id: reg.json.session_id }]);
  const tries = await env.DB.prepare("SELECT bucket FROM rate_limits").all();
  assert.deepEqual(tries.results, [{ bucket: "register:198.51.100.7" }]);
  assert.equal((await api(env, "GET", "/api/sync/vault", undefined, auth)).status, 200);
});
