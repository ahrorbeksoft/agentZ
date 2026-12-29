// Shared by connected apps' Worker tests: an app that signs in to a user's account the way an
// MCP client does.
import crypto from "node:crypto";
import assert from "node:assert/strict";
import worker from "./index.ts";
import { api, b64Bytes, registered, relayEnv } from "./test_support.mjs";

export const ORIGIN = "https://agent.1lc.uz";
export const LOOPBACK = "http://localhost:41234/callback";
const BROWSER =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";

/** An environment that lets connected apps in, and the account `sam` with a session. */
export async function appsEnv(overrides = {}) {
  const { env, publicKey } = relayEnv({ CONNECTED_APPS: "1", ...overrides });
  const { reg, auth } = await registered(env, "sam");
  return { env, publicKey, auth, userId: reg.json.user.id };
}

/** The key `registered` made of the password of `sam`; another number is a wrong password's. */
export const PASSWORD = 2;

export async function registerApp(env, metadata = {}) {
  return api(env, "POST", "/api/apps/register", {
    client_name: "Claude Code",
    redirect_uris: [LOOPBACK],
    ...metadata,
  });
}

export function pkce() {
  const verifier = crypto.randomBytes(32).toString("base64url");
  const challenge = crypto.createHash("sha256").update(verifier).digest("base64url");
  return { verifier, challenge };
}

/** The query an app opens the page with. An undefined value leaves its parameter out. */
export function authorizeQuery(clientId, challenge, changes = {}) {
  const params = {
    response_type: "code",
    client_id: clientId,
    redirect_uri: LOOPBACK,
    code_challenge: challenge,
    code_challenge_method: "S256",
    state: "st&te",
    resource: `${ORIGIN}/mcp`,
    scope: "agentz offline_access",
    ...changes,
  };
  return new URLSearchParams(
    Object.entries(params).filter(([, value]) => value !== undefined)
  ).toString();
}

export async function approve(env, query, { access = "full", username = "sam", password = PASSWORD } = {}) {
  return api(
    env,
    "POST",
    "/api/apps/approve",
    { query, access, username, auth_key: b64Bytes(32, password) },
    { "User-Agent": BROWSER }
  );
}

/** Posts a form, as OAuth's token and revocation endpoints take it. */
export async function form(env, pathname, fields) {
  const response = await worker.fetch(
    new Request(`${ORIGIN}${pathname}`, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams(fields).toString(),
    }),
    env
  );
  return { status: response.status, json: await response.json() };
}

/** An app approved and holding a code: what it needs to trade it, as the token form's fields. */
export async function approvedApp(env, { clientId, redirect = LOOPBACK, ...choice } = {}) {
  if (!clientId) {
    const app = await registerApp(env, { redirect_uris: [redirect], client_name: choice.name ?? "Claude Code" });
    assert.equal(app.status, 201);
    clientId = app.json.client_id;
  }
  const { verifier, challenge } = pkce();
  const allowed = await approve(env, authorizeQuery(clientId, challenge, { redirect_uri: redirect }), choice);
  assert.equal(allowed.status, 200, JSON.stringify(allowed.json));
  const back = new URL(allowed.json.go);
  return {
    back,
    fields: {
      grant_type: "authorization_code",
      client_id: clientId,
      code: back.searchParams.get("code"),
      code_verifier: verifier,
      redirect_uri: redirect,
      resource: `${ORIGIN}/mcp`,
    },
  };
}

/** An app all the way in: its id and tokens. */
export async function connectedApp(env, options) {
  const { fields } = await approvedApp(env, options);
  const traded = await form(env, "/api/apps/token", fields);
  assert.equal(traded.status, 200, JSON.stringify(traded.json));
  return {
    clientId: fields.client_id,
    access: traded.json.access_token,
    refresh: traded.json.refresh_token,
  };
}

export async function renewed(env, clientId, refresh, extra = {}) {
  return form(env, "/api/apps/token", {
    grant_type: "refresh_token",
    client_id: clientId,
    refresh_token: refresh,
    ...extra,
  });
}

/** The account's connected apps, as agentZ lists them. */
export async function appsOf(env, auth) {
  const listed = await api(env, "GET", "/api/apps", undefined, auth);
  assert.equal(listed.status, 200);
  return listed.json.apps;
}
