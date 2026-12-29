// Connected apps' sign-in (apps_oauth.ts), run by worker.test.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import worker from "./index.ts";
import { api, b64Bytes, makeEnv, registered } from "./test_support.mjs";
import {
  LOOPBACK,
  ORIGIN,
  approve,
  approvedApp,
  appsEnv,
  appsOf,
  authorizeQuery,
  connectedApp,
  form,
  pkce,
  registerApp,
  renewed,
} from "./apps_support.mjs";

const askPage = (env, query) => api(env, "POST", "/api/apps/request", { query });
const bearer = (token) => ({ Authorization: `Bearer ${token}` });

test("until connected apps are let in, none of their paths are there", async () => {
  const env = makeEnv();
  for (const [method, path] of [
    ["GET", "/.well-known/oauth-protected-resource"],
    ["GET", "/.well-known/oauth-authorization-server"],
    ["POST", "/api/apps/register"],
    ["POST", "/api/apps/approve"],
    ["POST", "/api/apps/token"],
    ["GET", "/api/apps"],
  ]) {
    assert.equal((await api(env, method, path)).status, 404, path);
  }
});

test("an app learns where to sign in from the two documents", async () => {
  const { env } = await appsEnv();
  for (const suffix of ["", "/mcp"]) {
    const resource = await api(env, "GET", `/.well-known/oauth-protected-resource${suffix}`);
    assert.equal(resource.json.resource, "https://agent.1lc.uz/mcp");
    assert.deepEqual(resource.json.authorization_servers, [ORIGIN]);
    assert.deepEqual(resource.json.scopes_supported, ["agentz"]);
    const server = await api(env, "GET", `/.well-known/oauth-authorization-server${suffix}`);
    assert.equal(server.json.issuer, ORIGIN);
    assert.deepEqual(server.json.code_challenge_methods_supported, ["S256"]);
    assert.deepEqual(server.json.token_endpoint_auth_methods_supported, ["none"]);
    // Announcing these makes apps use them in place of registering.
    assert.equal(server.json.client_id_metadata_document_supported, undefined);
  }
  const other = await api(env, "GET", "/.well-known/openid-configuration");
  assert.equal(other.status, 404);
  assert.equal(typeof other.json.error, "string");
});

test("an app signs in, renews, is listed, and signs out", async () => {
  const { env, auth } = await appsEnv();
  const app = await registerApp(env);
  assert.equal(app.status, 201);
  assert.equal(app.json.token_endpoint_auth_method, "none");
  const { verifier, challenge } = pkce();
  const redirect = "http://localhost:5999/callback";
  const query = authorizeQuery(app.json.client_id, challenge, { redirect_uri: redirect });

  const page = await askPage(env, query);
  assert.equal(page.status, 200);
  assert.equal(page.json.name, "Claude Code");
  assert.equal(page.json.goes_to, "localhost");
  assert.equal(page.json.on_computer, true);
  assert.deepEqual(page.json.levels.map((level) => level.id), ["read", "full"]);
  const denied = new URL(page.json.deny);
  assert.equal(denied.searchParams.get("error"), "access_denied");
  assert.equal(denied.searchParams.get("state"), "st&te");
  assert.equal(denied.searchParams.get("iss"), ORIGIN);

  const allowed = await approve(env, query, { access: "read" });
  assert.equal(allowed.status, 200);
  const back = new URL(allowed.json.go);
  assert.equal(`${back.origin}${back.pathname}`, redirect);
  assert.equal(back.searchParams.get("state"), "st&te");
  assert.equal(back.searchParams.get("iss"), ORIGIN);
  assert.deepEqual(await appsOf(env, auth), [], "nothing is connected before the code is used");

  const traded = await form(env, "/api/apps/token", {
    grant_type: "authorization_code",
    client_id: app.json.client_id,
    code: back.searchParams.get("code"),
    code_verifier: verifier,
    redirect_uri: redirect,
  });
  assert.equal(traded.status, 200);
  assert.equal(traded.json.token_type, "Bearer");
  assert.equal(traded.json.expires_in, 3600);

  const [listed] = await appsOf(env, auth);
  assert.equal(listed.name, "Claude Code");
  assert.equal(listed.goes_to, "localhost");
  assert.equal(listed.access, "Read only");
  assert.equal(listed.allowed_on, "Chrome on macOS");
  assert.equal(listed.last_used_at, null);
  assert.equal(listed.refresh_hash, undefined);

  const next = await renewed(env, app.json.client_id, traded.json.refresh_token);
  assert.equal(next.status, 200);
  assert.notEqual(next.json.refresh_token, traded.json.refresh_token);

  const out = await form(env, "/api/apps/revoke", { token: next.json.refresh_token });
  assert.equal(out.status, 200);
  assert.deepEqual(await appsOf(env, auth), []);
  assert.equal((await renewed(env, app.json.client_id, next.json.refresh_token)).json.error, "invalid_grant");
});

test("an app is only registered for places a sign-in may go back to", async () => {
  const { env } = await appsEnv();
  for (const redirect of [
    "https://claude.ai/api/mcp/auth_callback",
    "http://127.0.0.1/callback",
    "http://[::1]:8080/cb?from=agentz",
  ]) {
    assert.equal((await registerApp(env, { redirect_uris: [redirect] })).status, 201, redirect);
  }
  for (const redirects of [
    [],
    undefined,
    ["http://example.com/callback"],
    ["http://localhost.example.com/callback"],
    ["cursor://anysphere.cursor-mcp/oauth"],
    ["javascript:alert(1)"],
    ["https://claude.ai@evil.example/callback"],
    ["https://claude.ai\\@evil.example/callback"],
    ["https://claude.ai/callback#fragment"],
    // The browser takes these for a place on the page's own site.
    ["https:claude.ai/callback"],
    ["https:/claude.ai/callback"],
    ["https://claude.ai/\tcallback"],
    [`https://claude.ai/${"a".repeat(512)}`],
    [LOOPBACK, "http://example.com/"],
    Array(11).fill(LOOPBACK),
  ]) {
    const refused = await registerApp(env, { redirect_uris: redirects });
    assert.equal(refused.status, 400, String(redirects));
    assert.equal(refused.json.error, "invalid_redirect_uri");
  }
});

test("the page is told an app's name without what could change how it reads", async () => {
  const { env } = await appsEnv();
  const named = async (name) => (await registerApp(env, { client_name: name })).json.client_name;
  assert.equal(await named("Claude\u202e edoC\u0000\n\n x"), "Claude edoC x");
  assert.equal(await named("a".repeat(80)), "a".repeat(60));
  assert.equal(await named("Claude Code (agentz)"), "Claude Code");
  assert.equal(await named("\u200b"), "An app without a name");
  assert.equal(await named(undefined), "An app without a name");
  assert.equal(await named("\u3164\u2800\u115f"), "An app without a name");
  assert.equal(await named(`Codex ${"\u2800".repeat(9)} checked`), "Codex checked");
  assert.equal(await named(`C${"\u0301".repeat(40)}odex`), "C\u0301\u0301odex");
});

test("a request that can't be trusted is said on the page and never sent back", async () => {
  const { env } = await appsEnv();
  const app = (await registerApp(env, { redirect_uris: [LOOPBACK, "https://claude.ai/callback"] })).json;
  const { challenge } = pkce();
  const own = authorizeQuery(app.client_id, challenge);
  const forged = `${app.client_id.slice(0, -4)}AAAA`;
  for (const [why, query] of [
    ["an app nobody registered", authorizeQuery("https://evil.example/client.json", challenge)],
    ["a forged id", authorizeQuery(forged, challenge)],
    ["another host", authorizeQuery(app.client_id, challenge, { redirect_uri: "https://evil.example/callback" })],
    ["another path", authorizeQuery(app.client_id, challenge, { redirect_uri: "http://localhost:41234/other" })],
    ["https on another port", authorizeQuery(app.client_id, challenge, { redirect_uri: "https://claude.ai:8443/callback" })],
    ["https with a query added", authorizeQuery(app.client_id, challenge, { redirect_uri: "https://claude.ai/callback?x=1" })],
    ["another loopback name", authorizeQuery(app.client_id, challenge, { redirect_uri: "http://127.0.0.1:41234/callback" })],
    ["no redirect", authorizeQuery(app.client_id, challenge, { redirect_uri: undefined })],
    ["no PKCE", authorizeQuery(app.client_id, challenge, { code_challenge: undefined })],
    ["plain PKCE", authorizeQuery(app.client_id, challenge, { code_challenge_method: "plain" })],
    ["a parameter twice", `${own}&redirect_uri=${encodeURIComponent("https://claude.ai/callback")}`],
  ]) {
    for (const answer of [await askPage(env, query), await approve(env, query)]) {
      assert.equal(answer.status, 400, why);
      assert.equal(typeof answer.json.refused, "string", why);
      assert.equal(answer.json.back, undefined, why);
      assert.equal(answer.json.go, undefined, why);
    }
  }
});

test("a token is asked for agentZ's address alone", async () => {
  const { env } = await appsEnv();
  const app = (await registerApp(env)).json;
  const { challenge } = pkce();
  for (const resource of [undefined, `${ORIGIN}/mcp`, `${ORIGIN}/mcp/`]) {
    const page = await askPage(env, authorizeQuery(app.client_id, challenge, { resource }));
    assert.equal(page.status, 200, String(resource));
  }
  for (const [changes, error] of [
    [{ resource: "https://other.example/mcp" }, "invalid_target"],
    [{ resource: ORIGIN }, "invalid_target"],
    [{ response_type: "token" }, "unsupported_response_type"],
  ]) {
    const query = authorizeQuery(app.client_id, challenge, changes);
    const page = await askPage(env, query);
    assert.equal(page.status, 400);
    const back = new URL(page.json.back);
    assert.equal(back.host, "localhost:41234");
    assert.equal(back.searchParams.get("error"), error);
    assert.equal(back.searchParams.get("state"), "st&te");
    assert.equal(back.searchParams.get("iss"), ORIGIN);
    assert.equal((await approve(env, query)).json.go, undefined);
  }
  const { fields } = await approvedApp(env);
  const elsewhere = await form(env, "/api/apps/token", { ...fields, resource: "https://other.example/mcp" });
  assert.equal(elsewhere.json.error, "invalid_target");
  const { clientId, refresh } = await connectedApp(env);
  const renewal = await renewed(env, clientId, refresh, { resource: "https://other.example/mcp" });
  assert.equal(renewal.json.error, "invalid_target");
});

test("only the account's password lets an app in, within the login's limit", async () => {
  const { env, auth } = await appsEnv();
  const app = (await registerApp(env)).json;
  const query = authorizeQuery(app.client_id, pkce().challenge);
  const send = (body, headers) => api(env, "POST", "/api/apps/approve", { query, access: "full", ...body }, headers);

  const session = await send({}, auth);
  assert.equal(session.status, 401, "a session alone");
  assert.equal((await send({ username: "sam" }, auth)).status, 401);
  assert.equal((await approve(env, query, { password: 9 })).status, 401);
  assert.equal((await approve(env, query, { username: "nobody" })).status, 401);
  for (const access of [undefined, "", "threads", "FULL"]) {
    const unpicked = await send({ access, username: "sam", auth_key: b64Bytes(32, 2) });
    assert.equal(unpicked.status, 400, `level ${access}`);
  }
  const { n } = await env.DB.prepare("SELECT COUNT(*) AS n FROM connected_apps").first();
  assert.equal(n, 0);

  // The four wrong ones above count: 21 more are the login's 25.
  for (let i = 0; i < 21; i++) {
    assert.equal((await approve(env, query, { password: 9 })).status, 401);
  }
  assert.equal((await approve(env, query)).status, 429, "also with the right password");
  const login = await api(env, "POST", "/api/auth/login", { username: "sam", auth_key: b64Bytes(32, 2) });
  assert.equal(login.status, 429, "the two share one limit");
});

test("guesses sent at once are each counted", async () => {
  const { env } = await appsEnv();
  const app = (await registerApp(env)).json;
  const query = authorizeQuery(app.client_id, pkce().challenge);
  const tries = await Promise.all(Array.from({ length: 40 }, () => approve(env, query, { password: 9 })));
  const heard = (status) => tries.filter((answer) => answer.status === status).length;
  assert.deepEqual([heard(401), heard(429)], [25, 15]);
});

test("a code works once, for its app, its redirect and its verifier", async () => {
  const { env, auth } = await appsEnv();
  const other = (await registerApp(env)).json.client_id;
  for (const [why, change] of [
    ["another verifier", { code_verifier: pkce().verifier }],
    ["no verifier", { code_verifier: "" }],
    ["another app's id", { client_id: other }],
    ["another redirect", { redirect_uri: "http://localhost:9/callback" }],
  ]) {
    const { fields } = await approvedApp(env);
    const wrong = await form(env, "/api/apps/token", { ...fields, ...change });
    assert.equal(wrong.status, 400, why);
    assert.equal(wrong.json.error, "invalid_grant", why);
    const after = await form(env, "/api/apps/token", fields);
    assert.equal(after.json.error, "invalid_grant", `${why} spends the code`);
  }
  assert.deepEqual(await appsOf(env, auth), []);

  const twice = await approvedApp(env);
  const answers = await Promise.all([
    form(env, "/api/apps/token", twice.fields),
    form(env, "/api/apps/token", twice.fields),
  ]);
  assert.deepEqual(answers.map((answer) => answer.status).sort(), [200, 400]);
  assert.equal((await form(env, "/api/apps/token", twice.fields)).status, 400);

  const late = await approvedApp(env);
  await env.DB.prepare("UPDATE connected_apps SET expires_at = expires_at - 121 WHERE code_hash IS NOT NULL").run();
  assert.equal((await form(env, "/api/apps/token", late.fields)).json.error, "invalid_grant");
});

/** Goes on half an hour later, until the test ends. */
const halfAnHourOn = (t) => {
  const now = Date.now();
  t.mock.method(Date, "now", () => now + 30 * 60 * 1000);
};

test("the last two refresh tokens work, and an older one ends the approval", async (t) => {
  const { env, auth } = await appsEnv();
  const { clientId, refresh: first } = await connectedApp(env);
  const second = (await renewed(env, clientId, first)).json.refresh_token;
  // Its answer was lost: the app tries again with the one it has, a while later.
  halfAnHourOn(t);
  const third = (await renewed(env, clientId, first)).json.refresh_token;
  assert.ok(third);
  halfAnHourOn(t);
  assert.notEqual(third, second);
  const fourth = (await renewed(env, clientId, third)).json;
  assert.ok(fourth.refresh_token);

  const stranger = (await registerApp(env)).json.client_id;
  const theirs = await renewed(env, stranger, fourth.refresh_token);
  assert.equal(theirs.json.error, "invalid_grant");
  assert.equal((await appsOf(env, auth)).length, 1, "another app's id takes nothing from this one");

  const stolen = await renewed(env, clientId, first);
  assert.equal(stolen.json.error, "invalid_grant");
  assert.deepEqual(await appsOf(env, auth), []);
  assert.equal((await renewed(env, clientId, fourth.refresh_token)).json.error, "invalid_grant");
});

test("two processes of an app that renew at once keep it signed in", async (t) => {
  const { env, auth } = await appsEnv();
  const { clientId, refresh } = await connectedApp(env);
  const both = await Promise.all([renewed(env, clientId, refresh), renewed(env, clientId, refresh)]);
  const [one, other] = both.map((answer) => answer.json.refresh_token);
  assert.ok(one);
  assert.equal(one, other);
  assert.notEqual(one, refresh);
  halfAnHourOn(t);
  assert.equal((await renewed(env, clientId, one)).status, 200);
  assert.equal((await appsOf(env, auth)).length, 1);
});

test("a stolen refresh token used later ends the approval", async (t) => {
  const { env, auth } = await appsEnv();
  const { clientId, refresh } = await connectedApp(env);
  const thiefs = (await renewed(env, clientId, refresh)).json.refresh_token;
  halfAnHourOn(t);
  assert.equal((await renewed(env, clientId, refresh)).status, 200);
  assert.equal((await renewed(env, clientId, thiefs)).json.error, "invalid_grant");
  assert.deepEqual(await appsOf(env, auth), []);
});

test("a password change ends every approval, and one on its way adds nothing", async () => {
  const { env, auth } = await appsEnv();
  const changePassword = async (from, to) => {
    const changed = await api(
      env,
      "POST",
      "/api/auth/password",
      {
        current_auth_key: b64Bytes(32, from),
        new_client_salt: b64Bytes(16, to),
        new_kdf_iterations: 200000,
        new_auth_key: b64Bytes(32, to),
      },
      auth
    );
    assert.equal(changed.status, 200);
  };
  const { clientId, refresh } = await connectedApp(env);
  const waiting = await approvedApp(env);
  await changePassword(2, 7);
  assert.deepEqual(await appsOf(env, auth), []);
  assert.equal((await renewed(env, clientId, refresh)).json.error, "invalid_grant");
  assert.equal((await form(env, "/api/apps/token", waiting.fields)).json.error, "invalid_grant");

  // The password changes after the approval checked it and before it's written.
  const query = authorizeQuery(clientId, pkce().challenge);
  const prepare = env.DB.prepare;
  let raced = false;
  env.DB.prepare = (sql) => {
    if (raced || !sql.startsWith("INSERT OR REPLACE INTO connected_apps")) return prepare(sql);
    raced = true;
    const statement = prepare(sql);
    return {
      bind: (...values) => ({
        first: async () => {
          await changePassword(7, 8);
          return statement.bind(...values).first();
        },
      }),
    };
  };
  const passed = await approve(env, query, { password: 7 });
  assert.ok(raced);
  assert.equal(passed.status, 401);
  const { n } = await prepare("SELECT COUNT(*) AS n FROM connected_apps").first();
  assert.equal(n, 0);
});

test("Remove, 30 days unused and the account's deletion each end an approval", async () => {
  const { env, auth } = await appsEnv();
  const removed = await connectedApp(env);
  const [app] = await appsOf(env, auth);
  const other = await registered(env, "someone", 5);
  await api(env, "DELETE", `/api/apps/${app.id}`, undefined, other.auth);
  assert.equal((await appsOf(env, auth)).length, 1, "only its own user removes it");
  assert.deepEqual(await appsOf(env, other.auth), []);
  assert.equal((await api(env, "DELETE", `/api/apps/${app.id}`)).status, 401);
  assert.equal((await api(env, "DELETE", `/api/apps/${app.id}`, undefined, auth)).status, 200);
  assert.equal((await renewed(env, removed.clientId, removed.refresh)).json.error, "invalid_grant");

  const unused = await connectedApp(env);
  await env.DB.prepare("UPDATE connected_apps SET expires_at = expires_at - ?").bind(30 * 24 * 60 * 60 + 1).run();
  assert.deepEqual(await appsOf(env, auth), []);
  assert.equal((await renewed(env, unused.clientId, unused.refresh)).json.error, "invalid_grant");
  await worker.scheduled({}, env);
  const count = async () => (await env.DB.prepare("SELECT COUNT(*) AS n FROM connected_apps").first()).n;
  assert.equal(await count(), 0, "the sweep deletes it");

  const last = await connectedApp(env);
  const gone = await api(env, "DELETE", "/api/auth/account", { auth_key: b64Bytes(32, 2) }, auth);
  assert.equal(gone.status, 200);
  assert.equal(await count(), 0);
  assert.equal((await renewed(env, last.clientId, last.refresh)).json.error, "invalid_grant");
});

test("connecting an app again takes the old approval's place", async () => {
  const { env, auth } = await appsEnv();
  const before = await connectedApp(env, { access: "read" });
  const again = await connectedApp(env, { clientId: before.clientId, access: "full" });
  const apps = await appsOf(env, auth);
  assert.deepEqual(apps.map((app) => app.access), ["Full access"]);
  assert.equal((await renewed(env, before.clientId, before.refresh)).json.error, "invalid_grant");
  assert.equal((await renewed(env, again.clientId, again.refresh)).status, 200);
  // The same program on another computer registers for itself, and is an approval of its own.
  await connectedApp(env);
  assert.equal((await appsOf(env, auth)).length, 2);
});

test("an app's tokens open nothing of the account's", async () => {
  const { env, auth } = await appsEnv();
  const { clientId, access, refresh } = await connectedApp(env);
  for (const token of [access, refresh, clientId]) {
    for (const [method, path] of [
      ["GET", "/api/auth/sessions"],
      ["GET", "/api/sync/vault"],
      ["GET", "/api/apps"],
      ["POST", "/api/relay/access"],
    ]) {
      assert.equal((await api(env, method, path, undefined, bearer(token))).status, 401, path);
    }
    const app = await renewed(env, clientId, token === refresh ? access : token);
    assert.equal(app.json.error, "invalid_grant");
  }
  // Nor does a session renew anything.
  assert.equal((await renewed(env, clientId, auth.Authorization.slice(7))).json.error, "invalid_grant");
  assert.equal((await appsOf(env, auth)).length, 1);
});
