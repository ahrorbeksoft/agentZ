// Connected apps: Claude Code, Codex, claude.ai, ChatGPT and any MCP client with OAuth sign in
// to the user's account here, and then call agentZ's tools at `/mcp` (apps_mcp.ts).
//
// - An app registers itself (RFC 7591), which stores nothing: its id is what it said, sealed
//   (apps_tokens.ts). It then opens `/oauth/authorize` (site/web/oauth), where the user sees
//   who asks, picks what it may do (apps_levels.ts) and types the account's password. A session
//   alone lists apps and removes them, and never lets one in: the desktop app keeps its session
//   in a file, which any program on the computer can read.
// - An approval is one row (migrations/0007). It ends by Remove, the app's own sign-out, a
//   password change, 30 days unused, the account's deletion, and a refresh token that comes
//   back after a newer one was used, as somebody else has it then.
//
// Everything answers 404 until the variable CONNECTED_APPS is set.

import {
  ACCESS_TOKEN_SECS,
  appOfAccessToken,
  type Client,
  clientOf,
  hashed,
  newAccessToken,
  newClientId,
  nextChanging,
  randomToken,
  refreshParts,
  refreshToken,
} from "./apps_tokens.ts";
import { LEVELS, levelOf } from "./apps_levels.ts";
import {
  cleanName,
  isOurResource,
  readAuthorizeRequest,
  validRedirects,
  wayBack,
} from "./apps_requests.ts";
import { errorResponse, jsonResponse, nowSecs } from "./http.ts";
import type { D1PreparedStatement, Env, SessionRow } from "./index.ts";

/** How long a code works: someone signing in over SSH copies the address back by hand. */
const CODE_SECS = 2 * 60;
/** How long an approval lasts without being used. */
export const UNUSED_SECS = 30 * 24 * 60 * 60;
/** Renewals with the same token this close together are one app's: no longer than that takes,
 * as whoever stole a token goes unseen within it. */
const AT_ONCE_SECS = 10;
const MAX_BODY_BYTES = 64 * 1024;
const VERIFIER_RE = /^[A-Za-z0-9._~-]{43,128}$/;

/** What the account's own endpoints know how to check (index.ts). */
export interface AccountChecks {
  /** Counts a sign-in try, by the limit a login has. */
  withinLoginLimit(): Promise<boolean>;
  /** The user whose password this key is made from, or null. */
  userOf(username: unknown, authKey: unknown): Promise<{ id: string; auth_hash: string } | null>;
  session(): Promise<SessionRow | Response>;
}

export function connectedAppsOn(env: Env): boolean {
  return Boolean(env.CONNECTED_APPS?.trim());
}

/** The body of a request or an answer, or null when it's larger than `limit`. */
export async function bodyWithin(
  message: { body: ReadableStream<Uint8Array> | null },
  limit: number
): Promise<string | null> {
  if (!message.body) return "";
  const reader = message.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.length;
  }
  return new TextDecoder().decode(bytes);
}

async function jsonBody(request: Request): Promise<Record<string, unknown> | null> {
  const text = await bodyWithin(request, MAX_BODY_BYTES);
  try {
    const body: unknown = JSON.parse(text ?? "");
    return body && typeof body === "object" ? (body as Record<string, unknown>) : null;
  } catch {
    return null;
  }
}

/** An error in the form OAuth gives it. */
function oauthError(status: number, error: string, description: string): Response {
  return jsonResponse({ error, error_description: description }, status);
}

/** The two documents an app learns from where to sign in; any other name there is a 404. */
export function wellKnown(request: Request, env: Env): Response {
  const url = new URL(request.url);
  const origin = url.origin;
  const document = url.pathname.replace(/\/mcp$/, "");
  if (!connectedAppsOn(env)) return errorResponse(404, "Not found.");
  if (document === "/.well-known/oauth-protected-resource") {
    if (request.method !== "GET") return errorResponse(405, "Use GET.");
    return jsonResponse({
      resource: `${origin}/mcp`,
      resource_name: "agentZ",
      authorization_servers: [origin],
      scopes_supported: ["agentz"],
      bearer_methods_supported: ["header"],
    });
  }
  if (document === "/.well-known/oauth-authorization-server") {
    if (request.method !== "GET") return errorResponse(405, "Use GET.");
    return jsonResponse({
      issuer: origin,
      authorization_endpoint: `${origin}/oauth/authorize`,
      token_endpoint: `${origin}/api/apps/token`,
      registration_endpoint: `${origin}/api/apps/register`,
      revocation_endpoint: `${origin}/api/apps/revoke`,
      response_types_supported: ["code"],
      grant_types_supported: ["authorization_code", "refresh_token"],
      code_challenge_methods_supported: ["S256"],
      token_endpoint_auth_methods_supported: ["none"],
      revocation_endpoint_auth_methods_supported: ["none"],
      scopes_supported: ["agentz", "offline_access"],
      authorization_response_iss_parameter_supported: true,
    });
  }
  return errorResponse(404, "Not found.");
}

async function register(request: Request, env: Env): Promise<Response> {
  const body = await jsonBody(request);
  if (!body) return oauthError(400, "invalid_client_metadata", "Send the app's metadata as JSON.");
  const redirects = validRedirects(body.redirect_uris);
  if (!redirects) {
    return oauthError(
      400,
      "invalid_redirect_uri",
      "Each redirect must be https, or http on localhost, 127.0.0.1 or [::1]: at most 10, of 512 characters."
    );
  }
  const name = cleanName(body.client_name);
  const clientId = await newClientId(env, name, redirects);
  if (!clientId) return errorResponse(503, "Connected apps aren't configured on this server.");
  return jsonResponse(
    {
      client_id: clientId,
      client_id_issued_at: nowSecs(),
      client_name: name,
      redirect_uris: redirects,
      grant_types: ["authorization_code", "refresh_token"],
      response_types: ["code"],
      token_endpoint_auth_method: "none",
    },
    201
  );
}

/** What the page shows for the request it was opened with. */
async function describeRequest(request: Request, env: Env): Promise<Response> {
  const origin = new URL(request.url).origin;
  const read = await readAuthorizeRequest(env, origin, (await jsonBody(request))?.query);
  if (!("request" in read)) return jsonResponse(read, 400);
  const asked = read.request;
  return jsonResponse({
    name: asked.client.name,
    goes_to: asked.goesTo,
    on_computer: asked.onComputer,
    levels: LEVELS,
    deny: wayBack(asked.redirect, origin, asked.state, { error: "access_denied" }),
  });
}

/** What a browser calls itself, as the app names one ("Chrome on macOS"; `pairing.rs`). */
function browserName(agent: string): string {
  const find = (marks: [string, string][]) => marks.find(([mark]) => agent.includes(mark))?.[1];
  const browser =
    find([
      ["Edg/", "Edge"],
      ["Firefox/", "Firefox"],
      ["Chrome/", "Chrome"],
      ["Safari/", "Safari"],
    ]) ?? "A browser";
  const system = find([
    ["iPhone", "iPhone"],
    ["iPad", "iPad"],
    ["Android", "Android"],
    ["Mac OS X", "macOS"],
    ["Windows", "Windows"],
    ["Linux", "Linux"],
  ]);
  return system ? `${browser} on ${system}` : browser;
}

/** The user allows the app, with the key their password makes. */
async function approve(request: Request, env: Env, account: AccountChecks): Promise<Response> {
  const origin = new URL(request.url).origin;
  const body = await jsonBody(request);
  const read = await readAuthorizeRequest(env, origin, body?.query);
  if (!("request" in read)) return jsonResponse(read, 400);
  const level = levelOf(body?.access);
  if (!level) return errorResponse(400, "Pick what the app may do.");
  if (!(await account.withinLoginLimit())) {
    return errorResponse(429, "Too many sign-in attempts. Wait a few minutes and try again.");
  }
  const user = await account.userOf(body?.username, body?.auth_key);
  if (!user) return errorResponse(401, "That username or password isn’t right.");

  const asked = read.request;
  const code = randomToken();
  const now = nowSecs();
  // Adds nothing when the password changed since it was checked, which ends every approval.
  const added = await env.DB.prepare(
    "INSERT OR REPLACE INTO connected_apps (id, user_id, client_hash, name, goes_to, access, " +
      "allowed_on, created_at, expires_at, redirect_uri, code_challenge, code_hash) " +
      "SELECT ?, id, ?, ?, ?, ?, ?, ?, ?, ?, ?, ? FROM users WHERE id = ? AND auth_hash = ? " +
      "RETURNING id"
  )
    .bind(
      crypto.randomUUID(),
      await hashed(asked.clientId),
      asked.client.name,
      asked.goesTo,
      level.id,
      browserName(request.headers.get("User-Agent") ?? ""),
      now,
      now + CODE_SECS,
      asked.redirect,
      asked.challenge,
      await hashed(code),
      user.id,
      user.auth_hash
    )
    .first();
  if (!added) return errorResponse(401, "That username or password isn’t right.");
  return jsonResponse({ go: wayBack(asked.redirect, origin, asked.state, { code }) });
}

async function tokens(env: Env, app: string, family: string, changing: string): Promise<Response> {
  const access = await newAccessToken(env, app, nowSecs());
  if (!access) return errorResponse(503, "Connected apps aren't configured on this server.");
  return jsonResponse({
    access_token: access,
    token_type: "Bearer",
    expires_in: ACCESS_TOKEN_SECS,
    refresh_token: refreshToken(family, changing),
    scope: "agentz offline_access",
  });
}

function deleteApp(env: Env, id: string): D1PreparedStatement {
  return env.DB.prepare("DELETE FROM connected_apps WHERE id = ?").bind(id);
}

const deadCode = () => oauthError(400, "invalid_grant", "That code isn't good, or no longer.");

/** Trades a code for the app's tokens. Any try spends the code. */
async function tradeCode(form: URLSearchParams, clientHash: string, env: Env): Promise<Response> {
  const code = form.get("code");
  const verifier = form.get("code_verifier") ?? "";
  if (!code) return oauthError(400, "invalid_request", "A code is required.");
  // One statement takes the code, so two tries at once can't both have it.
  const taken = await env.DB.prepare(
    "UPDATE connected_apps SET code_hash = NULL WHERE code_hash = ? AND expires_at > ? " +
      "RETURNING id, client_hash, redirect_uri, code_challenge"
  )
    .bind(await hashed(code), nowSecs())
    .first<{ id: string; client_hash: string; redirect_uri: string; code_challenge: string }>();
  if (!taken) return deadCode();
  const good =
    taken.client_hash === clientHash &&
    taken.redirect_uri === form.get("redirect_uri") &&
    VERIFIER_RE.test(verifier) &&
    (await hashed(verifier)) === taken.code_challenge;
  if (!good) {
    await deleteApp(env, taken.id).run();
    return deadCode();
  }
  const [family, changing] = [randomToken(), randomToken()];
  const kept = await env.DB.prepare(
    "UPDATE connected_apps SET redirect_uri = NULL, code_challenge = NULL, refresh_family = ?, " +
      "refresh_hash = ?, expires_at = ? WHERE id = ? RETURNING id"
  )
    .bind(await hashed(family), await hashed(changing), nowSecs() + UNUSED_SECS, taken.id)
    .first();
  // Removed meanwhile, by a password change or a new approval of the same app.
  return kept ? tokens(env, taken.id, family, changing) : deadCode();
}

interface RefreshRow {
  id: string;
  client_hash: string;
  refresh_hash: string;
  previous_refresh_hash: string | null;
  refreshed_at: number | null;
}

async function rowOfFamily(env: Env, family: string): Promise<RefreshRow | null> {
  return env.DB.prepare(
    "SELECT id, client_hash, refresh_hash, previous_refresh_hash, refreshed_at FROM connected_apps " +
      "WHERE refresh_family = ? AND expires_at > ?"
  )
    .bind(await hashed(family), nowSecs())
    .first<RefreshRow>();
}

/**
 * Renews an app's tokens. The refresh token just used stays good until the one it got was used,
 * so an answer lost on the way signs nobody out. Two processes of an app that renew with the
 * same one at once get the same new one. Later, the second takes the first one's place, and an
 * older one than those means two hold the same token: the approval ends, and whoever isn't the
 * user is out with it.
 */
async function renew(form: URLSearchParams, clientHash: string, env: Env): Promise<Response> {
  const dead = () => oauthError(400, "invalid_grant", "The app was signed out. Connect it again.");
  const parts = refreshParts(form.get("refresh_token"));
  if (!parts) return dead();
  const presented = await hashed(parts.changing);
  // Another renewal can come between the read and the write; the next look sees it.
  for (let attempt = 0; attempt < 5; attempt++) {
    const row = await rowOfFamily(env, parts.family);
    if (!row || row.client_hash !== clientHash) return dead();
    if (presented !== row.refresh_hash && presented !== row.previous_refresh_hash) {
      await deleteApp(env, row.id).run();
      return dead();
    }
    const now = nowSecs();
    const isAtOnce =
      presented !== row.refresh_hash && row.refreshed_at !== null && now - row.refreshed_at < AT_ONCE_SECS;
    const at = isAtOnce && row.refreshed_at !== null ? row.refreshed_at : now;
    const changing = await nextChanging(env, parts.family, parts.changing, at);
    if (!changing) return dead();
    if (isAtOnce) return tokens(env, row.id, parts.family, changing);
    const renewed = await env.DB.prepare(
      "UPDATE connected_apps SET refresh_hash = ?, previous_refresh_hash = ?, refreshed_at = ?, expires_at = ? " +
        "WHERE id = ? AND refresh_hash = ? RETURNING id"
    )
      .bind(await hashed(changing), presented, now, now + UNUSED_SECS, row.id, row.refresh_hash)
      .first();
    if (renewed) return tokens(env, row.id, parts.family, changing);
  }
  return oauthError(503, "temporarily_unavailable", "Try again.");
}

/** The fields of a form-encoded OAuth request and the app that sent it, or why not. */
async function oauthForm(
  request: Request,
  env: Env
): Promise<{ form: URLSearchParams; client: Client | null } | Response> {
  const text = await bodyWithin(request, MAX_BODY_BYTES);
  if (text === null) return oauthError(413, "invalid_request", "That's too long.");
  const form = new URLSearchParams(text);
  return { form, client: await clientOf(env, form.get("client_id")) };
}

async function token(request: Request, env: Env): Promise<Response> {
  const read = await oauthForm(request, env);
  if (read instanceof Response) return read;
  const { form, client } = read;
  if (!client) {
    return oauthError(401, "invalid_client", "agentZ doesn't know this app. Register it again.");
  }
  if (!isOurResource(form.get("resource"), new URL(request.url).origin)) {
    return oauthError(400, "invalid_target", "Tokens are only for agentZ's own address.");
  }
  const clientHash = await hashed(form.get("client_id") ?? "");
  const grant = form.get("grant_type");
  if (grant === "authorization_code") return tradeCode(form, clientHash, env);
  if (grant === "refresh_token") return renew(form, clientHash, env);
  return oauthError(400, "unsupported_grant_type", "Use authorization_code or refresh_token.");
}

/** The app signs itself out. It hears yes whatever it sent, as OAuth asks (RFC 7009). */
async function revoke(request: Request, env: Env): Promise<Response> {
  const read = await oauthForm(request, env);
  if (read instanceof Response) return read;
  const sent = read.form.get("token");
  const parts = refreshParts(sent);
  const app = parts
    ? (await rowOfFamily(env, parts.family))?.id
    : await appOfAccessToken(env, sent, nowSecs());
  if (app) await deleteApp(env, app).run();
  return jsonResponse({});
}

async function list(request: Request, env: Env, session: SessionRow): Promise<Response> {
  const { results } = await env.DB.prepare(
    "SELECT id, name, goes_to, access, allowed_on, created_at, last_used_at, last_machine " +
      "FROM connected_apps WHERE user_id = ? AND refresh_family IS NOT NULL AND expires_at > ? " +
      "ORDER BY COALESCE(last_used_at, created_at) DESC"
  )
    .bind(session.user_id, nowSecs())
    .all<{ access: string; goes_to: string }>();
  const { machines } = (await env.DB.prepare(
    "SELECT COUNT(*) AS machines FROM relay_tunnels WHERE user_id = ?"
  )
    .bind(session.user_id)
    .first<{ machines: number }>()) ?? { machines: 0 };
  return jsonResponse({
    machines,
    address: `${new URL(request.url).origin}/mcp`,
    apps: results.map((app) => ({ ...app, access: levelOf(app.access)?.name ?? app.access })),
  });
}

/** The endpoints under `/api/apps`. */
export async function handleAppsApi(
  request: Request,
  env: Env,
  account: AccountChecks
): Promise<Response> {
  if (!connectedAppsOn(env)) return errorResponse(404, "Not found.");
  const path = new URL(request.url).pathname;
  const method = request.method;
  if (method === "POST") {
    if (path === "/api/apps/register") return register(request, env);
    if (path === "/api/apps/token") return token(request, env);
    if (path === "/api/apps/revoke") return revoke(request, env);
    if (path === "/api/apps/request") return describeRequest(request, env);
    if (path === "/api/apps/approve") return approve(request, env, account);
  }
  if (path === "/api/apps" && method === "GET") {
    const session = await account.session();
    return session instanceof Response ? session : list(request, env, session);
  }
  const removed = path.match(/^\/api\/apps\/([0-9a-f-]{36})$/)?.[1];
  if (removed && method === "DELETE") {
    const session = await account.session();
    if (session instanceof Response) return session;
    await env.DB.prepare("DELETE FROM connected_apps WHERE id = ? AND user_id = ?")
      .bind(removed, session.user_id)
      .run();
    return jsonResponse({ ok: true });
  }
  return errorResponse(404, "Not found.");
}

/** Ends every approval of an account, for the batch a password change or deletion runs. */
export function endUsersApps(env: Env, userId: string): D1PreparedStatement {
  return env.DB.prepare("DELETE FROM connected_apps WHERE user_id = ?").bind(userId);
}

/** Deletes codes nobody used and approvals unused for 30 days. */
export async function deleteExpiredApps(env: Env): Promise<void> {
  await env.DB.prepare("DELETE FROM connected_apps WHERE expires_at <= ?").bind(nowSecs()).run();
}
