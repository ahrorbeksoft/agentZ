// Cloud Relay's Worker tests (relay.ts, relay_access.ts), run by worker.test.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import worker from "./index.ts";
import { api, b64Bytes, mockCloudflare, registered, relayEnv } from "./test_support.mjs";

function bearer(token) {
  return { Authorization: `Bearer ${token}` };
}

/** The claims of an access credential whose signature `publicKey` verifies, or null. */
function verifiedClaims(credential, publicKey) {
  const [payload, signature, ...rest] = credential.split(".");
  if (!payload || !signature || rest.length) return null;
  const valid = crypto.verify(
    null,
    Buffer.from(payload),
    publicKey,
    Buffer.from(signature, "base64url")
  );
  return valid ? JSON.parse(Buffer.from(payload, "base64url").toString()) : null;
}

/** Links `machine_id` for the session in `auth`, as a machine's server does with an app's. */
async function link(env, auth, machineId = "mac-1234", port = 7400) {
  const linked = await api(
    env,
    "POST",
    "/api/relay/tunnels/ensure",
    { machine_id: machineId, name: "MacBook", port },
    auth
  );
  assert.equal(linked.status, 200, JSON.stringify(linked.json));
  return linked.json;
}

test("relay tunnel ensure, port update, heartbeat, idle reclaim, reprovision, and delete", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env, publicKey } = relayEnv({ RELAY_IDLE_RECLAIM_SECS: "60" });
    const { reg, auth } = await registered(env, "relay_owner");

    // Linking answers with the tunnel and the machine's own credential, the account and the
    // key it checks access with.
    const ensured = await link(env, auth);
    assert.match(ensured.hostname, /^t-[0-9a-f]{12}\.1lc\.uz$/);
    assert.equal(ensured.tunnel_id, "tun-1");
    assert.equal(ensured.tunnel_token, "tok-tun-1");
    assert.match(ensured.relay_token, /^azrelay_[A-Za-z0-9_-]{43}$/);
    assert.equal(ensured.account_id, reg.json.user.id);
    assert.equal(
      ensured.access_key,
      publicKey.export({ format: "jwk" }).x,
      "the public key a machine verifies with"
    );
    assert.equal(cloudflare.tunnels.get("tun-1").ingress[0].service, "http://127.0.0.1:7400");
    assert.equal(cloudflare.dns.size, 1);
    const machine = bearer(ensured.relay_token);

    // The machine beats with its own credential; a port change moves the tunnel.
    const hb = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", { port: 7401 }, machine);
    assert.equal(hb.status, 200);
    assert.equal(hb.json.access_key, ensured.access_key);
    assert.equal(cloudflare.tunnels.get("tun-1").ingress[0].service, "http://127.0.0.1:7401");
    // A session no longer beats for a machine that has its own credential.
    const bySession = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, auth);
    assert.equal(bySession.status, 403);

    // Away past the reclaim time, its tunnel and record go; its row and name stay.
    await env.DB.prepare("UPDATE relay_tunnels SET last_seen_at = last_seen_at - 300 WHERE machine_id = ?")
      .bind("mac-1234")
      .run();
    await worker.scheduled({}, env);
    assert.equal(cloudflare.tunnels.size, 0);
    assert.equal(cloudflare.dns.size, 0);

    const hbAfterReclaim = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", { port: 7401 }, machine);
    assert.equal(hbAfterReclaim.status, 410);
    assert.equal(hbAfterReclaim.json.reclaimed, true);

    // The machine provisions again with its own credential, under the same name, keeping it.
    const reprovisioned = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "MacBook", port: 7401 },
      machine
    );
    assert.equal(reprovisioned.status, 200);
    assert.equal(reprovisioned.json.hostname, ensured.hostname);
    assert.equal(reprovisioned.json.tunnel_id, "tun-2");
    assert.equal(reprovisioned.json.generation, 2);
    assert.equal(reprovisioned.json.relay_token, undefined);
    assert.equal(reprovisioned.json.access_key, ensured.access_key);

    // Another user cannot hijack the same machine_id.
    const other = await registered(env, "other_user", 3);
    const hijack = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "Evil", port: 7400 },
      other.auth
    );
    assert.equal(hijack.status, 409);

    // Unlinking with its credential removes the tunnel, the record, and the credential.
    const deleted = await api(env, "DELETE", "/api/relay/tunnels/mac-1234", undefined, machine);
    assert.equal(deleted.status, 200);
    assert.equal(cloudflare.tunnels.size, 0);
    assert.equal(cloudflare.dns.size, 0);
    const afterUnlink = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, machine);
    assert.equal(afterUnlink.status, 401);
  } finally {
    cloudflare.restore();
  }
});

test("a linked machine keeps its name and record for days away, and is reclaimed after a week", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "sleepy_owner");
    const ensured = await link(env, auth);
    const away = (secs) =>
      env.DB.prepare("UPDATE relay_tunnels SET last_seen_at = ? WHERE machine_id = ?")
        .bind(Math.floor(Date.now() / 1000) - secs, "mac-1234")
        .run();

    // Asleep overnight and over a weekend: the record a cafe's resolver has stays as it was.
    await away(3 * 24 * 60 * 60);
    await worker.scheduled({}, env);
    assert.equal(cloudflare.tunnels.size, 1);
    assert.equal(cloudflare.dns.size, 1);
    const back = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, bearer(ensured.relay_token));
    assert.equal(back.status, 200);
    assert.equal(back.json.hostname, ensured.hostname);

    // Gone longer than a week: reclaimed, and it comes back under the same name.
    await away(8 * 24 * 60 * 60);
    await worker.scheduled({}, env);
    assert.equal(cloudflare.tunnels.size, 0);
    assert.equal(cloudflare.dns.size, 0);
    const again = await api(
      env,
      "POST",
      "/api/relay/tunnels/ensure",
      { machine_id: "mac-1234", name: "MacBook", port: 7400 },
      bearer(ensured.relay_token)
    );
    assert.equal(again.status, 200);
    assert.equal(again.json.hostname, ensured.hostname);
    assert.equal(cloudflare.dns.size, 1);
  } finally {
    cloudflare.restore();
  }
});

test("a machine's relay credential works on its own relay endpoints and nothing else", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "scoped_owner");
    const mac = await link(env, auth, "mac-1234");
    const box = await link(env, auth, "box-5678");
    const machine = bearer(mac.relay_token);

    // Its own heartbeat works.
    assert.equal((await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, machine)).status, 200);

    // Nothing of the account's: not the vault, sessions, the user, or a password change.
    for (const [method, pathname, body] of [
      ["GET", "/api/sync/vault"],
      ["PUT", "/api/sync/vault", { expected_revision: 0, nonce: b64Bytes(12, 1), ciphertext: "x" }],
      ["GET", "/api/auth/sessions"],
      ["POST", "/api/auth/logout"],
      ["POST", "/api/auth/password", {}],
    ]) {
      const response = await api(env, method, pathname, body, machine);
      assert.equal(response.status, 401, `${method} ${pathname}`);
    }

    // Nor the account's other relay endpoints, nor another machine's.
    for (const [method, pathname, body] of [
      ["POST", "/api/relay/access", { hostname: box.hostname }],
      ["POST", "/api/relay/tunnels/box-5678/heartbeat", {}],
      ["POST", "/api/relay/tunnels/ensure", { machine_id: "box-5678", port: 7400 }],
      ["DELETE", "/api/relay/tunnels/box-5678"],
    ]) {
      const response = await api(env, method, pathname, body, machine);
      assert.equal(response.status, 403, `${method} ${pathname}`);
    }
    assert.equal(cloudflare.tunnels.size, 2, "the other machine's tunnel is untouched");

    // A made-up credential is no machine's.
    const forged = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, bearer(`azrelay_${"A".repeat(43)}`));
    assert.equal(forged.status, 401);

    // Linking again replaces the credential: the one before stops working.
    const relinked = await link(env, auth, "mac-1234");
    assert.notEqual(relinked.relay_token, mac.relay_token);
    assert.equal((await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, machine)).status, 401);
    assert.equal(
      (await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, bearer(relinked.relay_token))).status,
      200
    );

    // It's independent of sign-ins: signing out of the session that linked it changes nothing.
    assert.equal((await api(env, "POST", "/api/auth/logout", undefined, auth)).status, 200);
    assert.equal(
      (await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, bearer(relinked.relay_token))).status,
      200
    );
  } finally {
    cloudflare.restore();
  }
});

test("access credentials: signed per session and machine, and refused once the session ends", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env, publicKey } = relayEnv();
    const { reg, auth } = await registered(env, "cafe_goer");
    const ensured = await link(env, auth);

    const cafe = await api(env, "POST", "/api/auth/login", {
      username: "cafe_goer",
      auth_key: b64Bytes(32, 2),
      device_name: "Chrome on Windows",
      device_kind: "browser",
      remember: false,
    });
    assert.equal(cafe.status, 200);
    const cafeAuth = bearer(cafe.json.session_token);

    const before = Math.floor(Date.now() / 1000);
    const access = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, cafeAuth);
    assert.equal(access.status, 200);
    assert.equal(access.json.machine_id, "mac-1234");
    assert.equal(access.json.hostname, ensured.hostname);
    const claims = verifiedClaims(access.json.credential, publicKey);
    assert.ok(claims, "signed with the Worker's key");
    assert.equal(claims.typ, "agentz-relay-access");
    assert.equal(claims.acct, reg.json.user.id);
    assert.equal(claims.sess, cafe.json.session_id);
    assert.equal(claims.mach, "mac-1234");
    assert.equal(claims.exp - claims.iat, 5 * 60);
    assert.ok(claims.iat >= before);
    assert.equal(access.json.expires_at, claims.exp);
    // Another key doesn't verify it.
    const { publicKey: otherKey } = crypto.generateKeyPairSync("ed25519");
    assert.equal(verifiedClaims(access.json.credential, otherKey), null);

    // A machine that isn't the account's gets none.
    const stranger = await registered(env, "stranger", 5);
    const theirs = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, stranger.auth);
    assert.equal(theirs.status, 404);
    assert.equal((await api(env, "POST", "/api/relay/access", { hostname: "t-000000000000.1lc.uz" }, cafeAuth)).status, 404);

    // Renewal works while the session lives, and is refused once it's ended from another
    // device; the account's other devices keep theirs.
    assert.equal((await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, cafeAuth)).status, 200);
    const ended = await api(env, "DELETE", `/api/auth/sessions/${cafe.json.session_id}`, undefined, auth);
    assert.equal(ended.status, 200);
    const refused = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, cafeAuth);
    assert.equal(refused.status, 401);
    assert.equal((await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, auth)).status, 200);

    // A password change ends every other session's renewals.
    const phone = await api(env, "POST", "/api/auth/login", {
      username: "cafe_goer",
      auth_key: b64Bytes(32, 2),
      device_name: "Phone",
      device_kind: "browser",
    });
    const changed = await api(
      env,
      "POST",
      "/api/auth/password",
      {
        current_auth_key: b64Bytes(32, 2),
        new_client_salt: b64Bytes(16, 9),
        new_kdf_iterations: 200000,
        new_auth_key: b64Bytes(32, 9),
      },
      auth
    );
    assert.equal(changed.status, 200);
    const afterPassword = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, bearer(phone.json.session_token));
    assert.equal(afterPassword.status, 401);

    // An expired session gets none either.
    const later = await api(env, "POST", "/api/auth/login", {
      username: "cafe_goer",
      auth_key: b64Bytes(32, 9),
      device_kind: "browser",
      remember: false,
    });
    await env.DB.prepare("UPDATE sessions SET expires_at = 1 WHERE id = ?").bind(later.json.session_id).run();
    const expired = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, bearer(later.json.session_token));
    assert.equal(expired.status, 401);
  } finally {
    cloudflare.restore();
  }
});

test("without a signing key, Cloud Relay neither links nor lets anyone in", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv({}, false);
    const { auth } = await registered(env, "unsigned_owner");
    const linking = await api(env, "POST", "/api/relay/tunnels/ensure", { machine_id: "mac-1234", port: 7400 }, auth);
    assert.equal(linking.status, 503);
    assert.equal(cloudflare.tunnels.size, 0);
    const access = await api(env, "POST", "/api/relay/access", { hostname: "t-000000000000.1lc.uz" }, auth);
    assert.equal(access.status, 503);
  } finally {
    cloudflare.restore();
  }
});

test("a sign-in without Remember me reads the account and changes none of it", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "readonly_owner");
    const ensured = await link(env, auth);
    const pushed = await api(env, "PUT", "/api/sync/vault", { expected_revision: 0, nonce: b64Bytes(12, 1), ciphertext: "home" }, auth);
    assert.equal(pushed.status, 200);

    const cafe = await api(env, "POST", "/api/auth/login", {
      username: "readonly_owner",
      auth_key: b64Bytes(32, 2),
      device_kind: "browser",
      remember: false,
    });
    const cafeAuth = bearer(cafe.json.session_token);

    const read = await api(env, "GET", "/api/sync/vault", undefined, cafeAuth);
    assert.equal(read.status, 200);
    assert.equal(read.json.ciphertext, "home");
    const write = await api(env, "PUT", "/api/sync/vault", { expected_revision: 1, nonce: b64Bytes(12, 2), ciphertext: "cafe" }, cafeAuth);
    assert.equal(write.status, 403);
    assert.equal((await api(env, "GET", "/api/sync/vault", undefined, auth)).json.ciphertext, "home");

    // Nor does it link a machine or unlink one.
    const linking = await api(env, "POST", "/api/relay/tunnels/ensure", { machine_id: "box-5678", port: 7400 }, cafeAuth);
    assert.equal(linking.status, 403);
    const unlinking = await api(env, "DELETE", "/api/relay/tunnels/mac-1234", undefined, cafeAuth);
    assert.equal(unlinking.status, 403);
    assert.equal(cloudflare.tunnels.size, 1);

    // It still reaches the machines, with credentials of its own.
    const access = await api(env, "POST", "/api/relay/access", { hostname: ensured.hostname }, cafeAuth);
    assert.equal(access.status, 200);
  } finally {
    cloudflare.restore();
  }
});

test("a machine linked before relay credentials still beats on its session until it updates", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "legacy_owner");
    await link(env, auth);
    await env.DB.prepare("UPDATE relay_tunnels SET machine_token_hash = NULL WHERE machine_id = ?")
      .bind("mac-1234")
      .run();
    const hb = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, auth);
    assert.equal(hb.status, 200);

    // Its updated server swaps the session for a credential once, and the session no longer
    // keeps it up.
    const migrated = await link(env, auth);
    assert.match(migrated.relay_token, /^azrelay_/);
    assert.equal((await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", {}, auth)).status, 403);
  } finally {
    cloudflare.restore();
  }
});

test("a Cloudflare outage leaves a machine's tunnel and record; only one that's gone is made again", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "outage_owner");
    const ensured = await link(env, auth);
    const ensure = () =>
      api(
        env,
        "POST",
        "/api/relay/tunnels/ensure",
        { machine_id: "mac-1234", name: "MacBook", port: 7400 },
        bearer(ensured.relay_token)
      );

    // The tunnels' API is down while the records' isn't, at each of the calls that ask it.
    for (const down of [/cfd_tunnel/, /\/token$/]) {
      cloudflare.failing = (method, pathname) => down.test(pathname);
      assert.equal((await ensure()).status, 502);
      assert.deepEqual([...cloudflare.tunnels.keys()], ["tun-1"]);
      assert.equal(cloudflare.dns.size, 1);
    }
    cloudflare.failing = null;
    assert.equal((await ensure()).json.tunnel_id, "tun-1");

    // A record that went missing comes back.
    cloudflare.dns.clear();
    assert.equal((await ensure()).status, 200);
    assert.deepEqual(
      [...cloudflare.dns.values()].map((record) => [record.name, record.content]),
      [[ensured.hostname, "tun-1.cfargotunnel.com"]]
    );

    // Deleted at Cloudflare, which still answers for it and gives its token: made again.
    cloudflare.tunnels.get("tun-1").deleted_at = "2026-12-29T00:00:00Z";
    const again = await ensure();
    assert.equal(again.json.tunnel_id, "tun-2");
    assert.equal(again.json.hostname, ensured.hostname);
    assert.deepEqual(
      [...cloudflare.dns.values()].map((record) => record.content),
      ["tun-2.cfargotunnel.com"]
    );
  } finally {
    cloudflare.restore();
  }
});

test("a tunnel left behind at Cloudflare doesn't keep its machine from being linked again", async (t) => {
  t.mock.method(console, "error", () => {});
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "leftover_owner");
    const ensured = await link(env, auth);
    cloudflare.failing = (method) => method === "DELETE";
    const unlinked = await api(env, "DELETE", "/api/relay/tunnels/mac-1234", undefined, auth);
    assert.equal(unlinked.status, 200);
    assert.equal(cloudflare.tunnels.size, 1);
    assert.equal(console.error.mock.callCount(), 1);
    cloudflare.failing = null;

    const relinked = await link(env, auth);
    assert.equal(relinked.hostname, ensured.hostname);
    assert.equal(relinked.tunnel_id, "tun-2");
  } finally {
    cloudflare.restore();
  }
});

test("a heartbeat that changes nothing writes the time it was seen every ten minutes", async () => {
  const cloudflare = mockCloudflare();
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "steady_owner");
    const machine = bearer((await link(env, auth)).relay_token);
    const now = Math.floor(Date.now() / 1000);
    const seenAfterBeat = async (secondsAgo, body) => {
      await env.DB.prepare("UPDATE relay_tunnels SET last_seen_at = ?").bind(now - secondsAgo).run();
      const beat = await api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", body, machine);
      assert.equal(beat.status, 200);
      return now - (await env.DB.prepare("SELECT last_seen_at FROM relay_tunnels").first("last_seen_at"));
    };
    assert.equal(await seenAfterBeat(300, { port: 7400, name: "MacBook" }), 300);
    assert.ok((await seenAfterBeat(300, { port: 7400, name: "Renamed" })) <= 0);
    assert.ok((await seenAfterBeat(600, { port: 7400, name: "Renamed" })) <= 0);
  } finally {
    cloudflare.restore();
  }
});
