// agentZ accounts & end-to-end encrypted vault API on agent.1lc.uz (design/user-account).
// Serves static web app assets for non-/api/* paths and handles /api/auth/* and /api/sync/*
// against Cloudflare D1. All synced settings, machines, and device tokens arrive as opaque
// AES-256-GCM ciphertext; this Worker never sees plaintext passwords or vault contents.

import { handleMcp } from "./apps_mcp.ts";
import { deleteExpiredApps, endUsersApps, handleAppsApi, wellKnown } from "./apps_oauth.ts";
import {
  deleteAllUserRelayTunnels,
  handleMachineRelayApi,
  handleRelayApi,
  reclaimIdleTunnels,
} from "./relay.ts";
import { machineTokenOf } from "./relay_access.ts";
import { reachMachines } from "./relay_reach.ts";
import { serveWasm } from "./wasm.ts";

export interface D1PreparedStatement {
  bind(...values: unknown[]): D1PreparedStatement;
  first<T = Record<string, unknown>>(colName?: string): Promise<T | null>;
  run<T = Record<string, unknown>>(): Promise<{ success: boolean; meta?: { changes?: number } }>;
  all<T = Record<string, unknown>>(): Promise<{ results: T[] }>;
}

export interface D1Database {
  prepare(query: string): D1PreparedStatement;
  batch<T = unknown>(statements: D1PreparedStatement[]): Promise<T[]>;
}

export interface Fetcher {
  fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response>;
}

export interface Env {
  ASSETS: Fetcher;
  DB: D1Database;
  PRELOGIN_PEPPER?: string;
  /** Optional comma-separated reusable invite codes (in addition to D1 `invite_codes`). */
  INVITE_CODES?: string;
  /** Cloudflare API credentials for Cloud Relay tunnel provisioning. */
  CF_API_TOKEN?: string;
  CF_ACCOUNT_ID?: string;
  CF_ZONE_ID?: string;
  RELAY_DOMAIN?: string;
  MAX_TUNNELS_PER_USER?: string;
  RELAY_IDLE_RECLAIM_SECS?: string;
  CF_API_BASE_URL?: string;
  /** Ed25519 private key (PKCS #8 DER, base64) signing Cloud Relay access (relay_access.ts). */
  RELAY_SIGNING_KEY?: string;
  /** Set once connected apps are let in (apps_oauth.ts); without it their paths answer 404. */
  CONNECTED_APPS?: string;
}

const SESSION_COOKIE = "agentz_session";
const SESSION_TTL_SECS = 30 * 24 * 60 * 60;
/** A session without Remember me: it ends after this long unused… */
const UNREMEMBERED_IDLE_SECS = 2 * 60 * 60;
/** …and this long after signing in, however it's used. */
const UNREMEMBERED_MAX_SECS = 12 * 60 * 60;
const SERVER_PBKDF2_ITERATIONS = 100_000;
const DEFAULT_CLIENT_KDF_ITERATIONS = 200_000;
const MIN_CLIENT_KDF_ITERATIONS = 100_000;
const MAX_CLIENT_KDF_ITERATIONS = 1_000_000;
const MAX_VAULT_CIPHERTEXT_BYTES = 2 * 1024 * 1024;
const USERNAME_RE = /^[a-zA-Z0-9][a-zA-Z0-9._-]{2,31}$/;

const encoder = new TextEncoder();

interface UserRow {
  id: string;
  username: string;
  username_lower: string;
  client_salt: string;
  kdf_iterations: number;
  server_salt: string;
  auth_hash: string;
  created_at: number;
  updated_at: number;
}

export interface SessionRow {
  id: string;
  user_id: string;
  username: string;
  device_name: string;
  device_kind: string;
  created_at: number;
  last_seen_at: number;
  expires_at: number;
  remembered: number;
  ends_at: number | null;
}

/** When a session used at `now` expires: 30 days on for a remembered one, 2 hours on (but never
 * past its hard end) for one without Remember me. */
function sessionExpiry(now: number, remembered: boolean, endsAt: number | null): number {
  if (remembered) return now + SESSION_TTL_SECS;
  const idle = now + UNREMEMBERED_IDLE_SECS;
  return endsAt === null ? idle : Math.min(idle, endsAt);
}

interface VaultRow {
  user_id: string;
  revision: number;
  nonce: string;
  ciphertext: string;
  updated_at: number;
}

function nowSecs(): number {
  return Math.floor(Date.now() / 1000);
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary);
}

function fromBase64(b64: string): Uint8Array | null {
  try {
    const binary = atob(b64);
    const out = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
      out[i] = binary.charCodeAt(i);
    }
    return out;
  } catch {
    return null;
  }
}

function randomBytes(len: number): Uint8Array {
  const bytes = new Uint8Array(len);
  crypto.getRandomValues(bytes);
  return bytes;
}

function randomId(): string {
  return crypto.randomUUID();
}

function constantTimeEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

async function sha256Base64(input: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(input));
  return toBase64(new Uint8Array(digest));
}

async function hashAuthKey(authKeyB64: string, serverSaltB64: string): Promise<string> {
  const keyBytes = fromBase64(authKeyB64);
  const saltBytes = fromBase64(serverSaltB64);
  if (!keyBytes || !saltBytes || keyBytes.length < 16 || saltBytes.length < 16) {
    throw new Error("invalid auth key or salt");
  }
  const baseKey = await crypto.subtle.importKey("raw", keyBytes, "PBKDF2", false, ["deriveBits"]);
  const bits = await crypto.subtle.deriveBits(
    { name: "PBKDF2", hash: "SHA-256", salt: saltBytes, iterations: SERVER_PBKDF2_ITERATIONS },
    baseKey,
    256
  );
  return toBase64(new Uint8Array(bits));
}

async function verifyAuthKey(
  authKeyB64: string,
  serverSaltB64: string,
  expectedHashB64: string
): Promise<boolean> {
  try {
    const actual = fromBase64(await hashAuthKey(authKeyB64, serverSaltB64));
    const expected = fromBase64(expectedHashB64);
    if (!actual || !expected) return false;
    return constantTimeEqual(actual, expected);
  } catch {
    return false;
  }
}

async function dummySaltFor(usernameLower: string, pepper: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    encoder.encode(`agentz-prelogin-v1:${pepper}:${usernameLower}`)
  );
  return toBase64(new Uint8Array(digest).slice(0, 16));
}

function jsonResponse(
  body: unknown,
  status = 200,
  extraHeaders: Record<string, string> = {}
): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      ...extraHeaders,
    },
  });
}

function errorResponse(status: number, message: string, extra?: Record<string, unknown>): Response {
  return jsonResponse({ error: message, ...extra }, status);
}

function parseCookies(header: string | null): Record<string, string> {
  const out: Record<string, string> = {};
  if (!header) return out;
  for (const part of header.split(";")) {
    const idx = part.indexOf("=");
    if (idx <= 0) continue;
    const key = part.slice(0, idx).trim();
    const val = part.slice(idx + 1).trim();
    out[key] = val;
  }
  return out;
}

function sessionCookieHeader(token: string, request: Request, maxAge: number): string {
  const url = new URL(request.url);
  const secure = url.protocol === "https:" ? "; Secure" : "";
  return `${SESSION_COOKIE}=${token}; Path=/api; HttpOnly; SameSite=Lax; Max-Age=${maxAge}${secure}`;
}

/**
 * The session cookie for a new session, or none for a browser that signed in without Remember
 * me: the app sends its token itself, and a cookie would keep the session in the browser after
 * the tab closes (the user's decision of December 16, 2026, for public computers).
 */
function newSessionHeaders(token: string, request: Request, remember: unknown): Record<string, string> {
  if (remember === false) return {};
  return { "Set-Cookie": sessionCookieHeader(token, request, SESSION_TTL_SECS) };
}

function extractToken(request: Request): { token: string; fromCookie: boolean } | null {
  const auth = request.headers.get("Authorization");
  if (auth && auth.startsWith("Bearer ")) {
    const token = auth.slice(7).trim();
    if (token.length >= 16) return { token, fromCookie: false };
  }
  const cookies = parseCookies(request.headers.get("Cookie"));
  const cookieToken = cookies[SESSION_COOKIE];
  if (cookieToken && cookieToken.length >= 16) {
    return { token: cookieToken, fromCookie: true };
  }
  return null;
}

function checkSameOriginCsrf(request: Request, fromCookie: boolean): boolean {
  if (!fromCookie) return true;
  if (request.method === "GET" || request.method === "HEAD") return true;
  const origin = request.headers.get("Origin");
  if (origin) {
    const reqUrl = new URL(request.url);
    return origin === reqUrl.origin;
  }
  return request.headers.get("X-AgentZ-Client") === "1";
}

async function readJson<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T;
  } catch {
    return null;
  }
}

function clientIp(request: Request): string {
  return (
    request.headers.get("CF-Connecting-IP") ||
    request.headers.get("X-Forwarded-For")?.split(",")[0]?.trim() ||
    "local"
  );
}

async function enforceRateLimit(
  db: D1Database,
  action: string,
  ip: string,
  limit: number,
  windowSecs: number
): Promise<boolean> {
  const now = nowSecs();
  const bucket = `${action}:${ip}`;
  const row = await db
    .prepare("SELECT count, window_start FROM rate_limits WHERE bucket = ?")
    .bind(bucket)
    .first<{ count: number; window_start: number }>();

  if (!row || now - row.window_start >= windowSecs) {
    await db
      .prepare(
        "INSERT INTO rate_limits (bucket, count, window_start) VALUES (?, 1, ?) " +
          "ON CONFLICT(bucket) DO UPDATE SET count = 1, window_start = excluded.window_start"
      )
      .bind(bucket, now)
      .run();
    return true;
  }
  if (row.count >= limit) {
    return false;
  }
  await db
    .prepare("UPDATE rate_limits SET count = count + 1 WHERE bucket = ?")
    .bind(bucket)
    .run();
  return true;
}

async function createSession(
  db: D1Database,
  userId: string,
  deviceName: string,
  deviceKind: string,
  remembered: boolean
): Promise<{ id: string; token: string; expiresAt: number }> {
  const id = randomId();
  const token = toBase64(randomBytes(32))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
  const tokenHash = await sha256Base64(token);
  const now = nowSecs();
  const endsAt = remembered ? null : now + UNREMEMBERED_MAX_SECS;
  const expiresAt = sessionExpiry(now, remembered, endsAt);
  const safeName = (deviceName || "Unknown device").trim().slice(0, 80) || "Unknown device";
  const safeKind = deviceKind === "browser" ? "browser" : "desktop";

  await db
    .prepare(
      "INSERT INTO sessions (id, user_id, token_hash, device_name, device_kind, created_at, last_seen_at, expires_at, remembered, ends_at) " +
        "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(id, userId, tokenHash, safeName, safeKind, now, now, expiresAt, remembered ? 1 : 0, endsAt)
    .run();

  return { id, token, expiresAt };
}

async function authenticate(
  request: Request,
  db: D1Database
): Promise<{ session: SessionRow; fromCookie: boolean } | Response> {
  const extracted = extractToken(request);
  if (!extracted) {
    return errorResponse(401, "Sign in required.");
  }
  if (!checkSameOriginCsrf(request, extracted.fromCookie)) {
    return errorResponse(403, "Cross-origin request rejected.");
  }
  const tokenHash = await sha256Base64(extracted.token);
  const now = nowSecs();
  const session = await db
    .prepare(
      "SELECT s.id, s.user_id, u.username, s.device_name, s.device_kind, s.created_at, s.last_seen_at, s.expires_at, s.remembered, s.ends_at " +
        "FROM sessions s JOIN users u ON u.id = s.user_id " +
        "WHERE s.token_hash = ? AND s.expires_at > ?"
    )
    .bind(tokenHash, now)
    .first<SessionRow>();

  if (!session) {
    return errorResponse(401, "Session expired or signed out.");
  }

  // Refresh last_seen_at at most once a minute to keep D1 writes tiny.
  if (now - session.last_seen_at >= 60) {
    await db
      .prepare("UPDATE sessions SET last_seen_at = ?, expires_at = ? WHERE id = ?")
      .bind(now, sessionExpiry(now, session.remembered !== 0, session.ends_at), session.id)
      .run();
  }

  return { session, fromCookie: extracted.fromCookie };
}

function validateUsername(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return USERNAME_RE.test(trimmed) ? trimmed : null;
}

function validateKdfParams(
  clientSalt: unknown,
  kdfIterations: unknown,
  authKey: unknown
): { clientSalt: string; kdfIterations: number; authKey: string } | null {
  if (typeof clientSalt !== "string" || typeof authKey !== "string") return null;
  if (typeof kdfIterations !== "number" || !Number.isInteger(kdfIterations)) return null;
  if (kdfIterations < MIN_CLIENT_KDF_ITERATIONS || kdfIterations > MAX_CLIENT_KDF_ITERATIONS) {
    return null;
  }
  const saltBytes = fromBase64(clientSalt);
  const keyBytes = fromBase64(authKey);
  if (!saltBytes || saltBytes.length < 16 || saltBytes.length > 64) return null;
  if (!keyBytes || keyBytes.length !== 32) return null;
  return { clientSalt, kdfIterations, authKey };
}

function validateVaultPayload(
  nonce: unknown,
  ciphertext: unknown
): { nonce: string; ciphertext: string } | string {
  if (typeof nonce !== "string" || typeof ciphertext !== "string") {
    return "Vault nonce and ciphertext are required.";
  }
  const nonceBytes = fromBase64(nonce);
  if (!nonceBytes || nonceBytes.length !== 12) {
    return "Vault nonce must be 12 random bytes.";
  }
  if (ciphertext.length === 0 || ciphertext.length > MAX_VAULT_CIPHERTEXT_BYTES) {
    return "Vault ciphertext is empty or exceeds the 2 MB limit.";
  }
  return { nonce, ciphertext };
}

function matchesEnvInviteCode(candidate: string, envCodes: string | undefined): boolean {
  if (!envCodes) return false;
  const candidateBytes = encoder.encode(candidate);
  for (const raw of envCodes.split(",")) {
    const allowed = raw.trim();
    if (!allowed) continue;
    if (constantTimeEqual(candidateBytes, encoder.encode(allowed))) {
      return true;
    }
  }
  return false;
}

async function handleApi(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method;

  if (path === "/api/auth/prelogin" && method === "POST") {
    const body = await readJson<{ username?: unknown }>(request);
    const username = validateUsername(body?.username);
    if (!username) {
      return errorResponse(400, "Enter a valid username (3–32 letters, numbers, ., _, -).");
    }
    const lower = username.toLowerCase();
    const row = await env.DB.prepare(
      "SELECT client_salt, kdf_iterations FROM users WHERE username_lower = ?"
    )
      .bind(lower)
      .first<{ client_salt: string; kdf_iterations: number }>();

    if (row) {
      return jsonResponse({
        client_salt: row.client_salt,
        kdf_iterations: row.kdf_iterations,
      });
    }
    return jsonResponse({
      client_salt: await dummySaltFor(lower, env.PRELOGIN_PEPPER || "agentz"),
      kdf_iterations: DEFAULT_CLIENT_KDF_ITERATIONS,
    });
  }

  if (path === "/api/auth/register" && method === "POST") {
    const allowed = await enforceRateLimit(env.DB, "register", clientIp(request), 10, 3600);
    if (!allowed) {
      return errorResponse(429, "Too many sign-up attempts. Try again later.");
    }
    const body = await readJson<{
      username?: unknown;
      invite_code?: unknown;
      client_salt?: unknown;
      kdf_iterations?: unknown;
      auth_key?: unknown;
      device_name?: unknown;
      device_kind?: unknown;
      remember?: unknown;
    }>(request);

    const inviteCode = typeof body?.invite_code === "string" ? body.invite_code.trim() : "";
    if (!inviteCode) {
      return errorResponse(403, "An invite code is required. Registrations are currently invite-only.");
    }

    const username = validateUsername(body?.username);
    if (!username) {
      return errorResponse(400, "Username must be 3–32 characters (letters, numbers, ., _, -).");
    }
    const kdf = validateKdfParams(body?.client_salt, body?.kdf_iterations, body?.auth_key);
    if (!kdf) {
      return errorResponse(400, "Invalid key derivation parameters.");
    }

    const lower = username.toLowerCase();
    const existing = await env.DB.prepare("SELECT id FROM users WHERE username_lower = ?")
      .bind(lower)
      .first<{ id: string }>();
    if (existing) {
      return errorResponse(409, "That username is already taken.");
    }

    const now = nowSecs();
    let consumedDbInvite = false;
    if (!matchesEnvInviteCode(inviteCode, env.INVITE_CODES)) {
      const consumed = await env.DB.prepare(
        "UPDATE invite_codes SET uses = uses + 1 " +
          "WHERE code = ? AND uses < max_uses AND (expires_at IS NULL OR expires_at > ?)"
      )
        .bind(inviteCode, now)
        .run();
      if ((consumed.meta?.changes ?? 0) !== 1) {
        return errorResponse(403, "Invalid or expired invite code.");
      }
      consumedDbInvite = true;
    }

    const userId = randomId();
    const serverSalt = toBase64(randomBytes(16));
    const authHash = await hashAuthKey(kdf.authKey, serverSalt);

    try {
      await env.DB.prepare(
        "INSERT INTO users (id, username, username_lower, client_salt, kdf_iterations, server_salt, auth_hash, created_at, updated_at) " +
          "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"
      )
        .bind(
          userId,
          username,
          lower,
          kdf.clientSalt,
          kdf.kdfIterations,
          serverSalt,
          authHash,
          now,
          now
        )
        .run();
    } catch {
      if (consumedDbInvite) {
        await env.DB.prepare(
          "UPDATE invite_codes SET uses = MAX(uses - 1, 0) WHERE code = ?"
        )
          .bind(inviteCode)
          .run();
      }
      return errorResponse(409, "That username is already taken.");
    }

    const session = await createSession(
      env.DB,
      userId,
      typeof body?.device_name === "string" ? body.device_name : "agentZ",
      typeof body?.device_kind === "string" ? body.device_kind : "desktop",
      body?.remember !== false
    );

    return jsonResponse(
      {
        user: { id: userId, username },
        session_id: session.id,
        session_token: session.token,
        expires_at: session.expiresAt,
        vault_revision: 0,
      },
      201,
      newSessionHeaders(session.token, request, body?.remember)
    );
  }

  if (path === "/api/auth/login" && method === "POST") {
    const allowed = await enforceRateLimit(env.DB, "login", clientIp(request), 25, 900);
    if (!allowed) {
      return errorResponse(429, "Too many sign-in attempts. Wait a few minutes and try again.");
    }
    const body = await readJson<{
      username?: unknown;
      auth_key?: unknown;
      device_name?: unknown;
      device_kind?: unknown;
      remember?: unknown;
    }>(request);

    const username = validateUsername(body?.username);
    const authKey = typeof body?.auth_key === "string" ? body.auth_key : "";
    if (!username || !authKey) {
      return errorResponse(400, "Username and password are required.");
    }

    const user = await env.DB.prepare("SELECT * FROM users WHERE username_lower = ?")
      .bind(username.toLowerCase())
      .first<UserRow>();
    if (!user || !(await verifyAuthKey(authKey, user.server_salt, user.auth_hash))) {
      return errorResponse(401, "Invalid username or password.");
    }

    const session = await createSession(
      env.DB,
      user.id,
      typeof body?.device_name === "string" ? body.device_name : "agentZ",
      typeof body?.device_kind === "string" ? body.device_kind : "desktop",
      body?.remember !== false
    );

    const vault = await env.DB.prepare("SELECT revision FROM sync_vaults WHERE user_id = ?")
      .bind(user.id)
      .first<{ revision: number }>();

    return jsonResponse(
      {
        user: { id: user.id, username: user.username },
        session_id: session.id,
        session_token: session.token,
        expires_at: session.expiresAt,
        vault_revision: vault?.revision ?? 0,
      },
      200,
      newSessionHeaders(session.token, request, body?.remember)
    );
  }

  if (path === "/api/auth/logout" && method === "POST") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    await env.DB.prepare("DELETE FROM sessions WHERE id = ?").bind(auth.session.id).run();
    return jsonResponse({ ok: true }, 200, {
      "Set-Cookie": sessionCookieHeader("", request, 0),
    });
  }

  if (path === "/api/auth/me" && method === "GET") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const vault = await env.DB.prepare(
      "SELECT revision, updated_at FROM sync_vaults WHERE user_id = ?"
    )
      .bind(auth.session.user_id)
      .first<{ revision: number; updated_at: number }>();

    return jsonResponse({
      user: { id: auth.session.user_id, username: auth.session.username },
      session_id: auth.session.id,
      vault_revision: vault?.revision ?? 0,
      vault_updated_at: vault?.updated_at ?? null,
    });
  }

  if (path === "/api/auth/sessions" && method === "GET") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const now = nowSecs();
    const { results } = await env.DB.prepare(
      "SELECT id, device_name, device_kind, created_at, last_seen_at, expires_at " +
        "FROM sessions WHERE user_id = ? AND expires_at > ? ORDER BY last_seen_at DESC"
    )
      .bind(auth.session.user_id, now)
      .all<{
        id: string;
        device_name: string;
        device_kind: string;
        created_at: number;
        last_seen_at: number;
        expires_at: number;
      }>();

    return jsonResponse({
      sessions: results.map((s) => ({
        id: s.id,
        device_name: s.device_name,
        device_kind: s.device_kind,
        created_at: s.created_at,
        last_seen_at: s.last_seen_at,
        current: s.id === auth.session.id,
      })),
    });
  }

  if (path.startsWith("/api/auth/sessions/") && method === "DELETE") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const targetId = decodeURIComponent(path.slice("/api/auth/sessions/".length));
    if (!targetId) return errorResponse(400, "Session id required.");
    await env.DB.prepare("DELETE FROM sessions WHERE id = ? AND user_id = ?")
      .bind(targetId, auth.session.user_id)
      .run();
    return jsonResponse({ ok: true });
  }

  if (path === "/api/auth/password" && method === "POST") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const body = await readJson<{
      current_auth_key?: unknown;
      new_client_salt?: unknown;
      new_kdf_iterations?: unknown;
      new_auth_key?: unknown;
      vault?: { expected_revision?: unknown; nonce?: unknown; ciphertext?: unknown };
    }>(request);

    const currentKey = typeof body?.current_auth_key === "string" ? body.current_auth_key : "";
    const kdf = validateKdfParams(
      body?.new_client_salt,
      body?.new_kdf_iterations,
      body?.new_auth_key
    );
    if (!currentKey || !kdf) {
      return errorResponse(400, "Current and new password keys are required.");
    }

    const user = await env.DB.prepare("SELECT * FROM users WHERE id = ?")
      .bind(auth.session.user_id)
      .first<UserRow>();
    if (!user || !(await verifyAuthKey(currentKey, user.server_salt, user.auth_hash))) {
      return errorResponse(401, "Current password is incorrect.");
    }

    const existingVault = await env.DB.prepare("SELECT * FROM sync_vaults WHERE user_id = ?")
      .bind(user.id)
      .first<VaultRow>();

    let nextRevision = existingVault?.revision ?? 0;
    const now = nowSecs();
    const statements: D1PreparedStatement[] = [];

    if (body?.vault) {
      const expected =
        typeof body.vault.expected_revision === "number" ? body.vault.expected_revision : -1;
      if (expected !== nextRevision) {
        return errorResponse(409, "Vault changed on another device. Sync first and try again.", {
          revision: nextRevision,
          nonce: existingVault?.nonce ?? null,
          ciphertext: existingVault?.ciphertext ?? null,
          updated_at: existingVault?.updated_at ?? null,
        });
      }
      const checked = validateVaultPayload(body.vault.nonce, body.vault.ciphertext);
      if (typeof checked === "string") return errorResponse(400, checked);
      nextRevision += 1;
      statements.push(
        env.DB.prepare(
          "INSERT INTO sync_vaults (user_id, revision, nonce, ciphertext, updated_at) VALUES (?, ?, ?, ?, ?) " +
            "ON CONFLICT(user_id) DO UPDATE SET revision = excluded.revision, nonce = excluded.nonce, " +
            "ciphertext = excluded.ciphertext, updated_at = excluded.updated_at"
        ).bind(user.id, nextRevision, checked.nonce, checked.ciphertext, now)
      );
    } else if (existingVault) {
      return errorResponse(400, "Re-encrypted vault is required when changing password.");
    }

    const newServerSalt = toBase64(randomBytes(16));
    const newAuthHash = await hashAuthKey(kdf.authKey, newServerSalt);
    statements.unshift(
      env.DB.prepare(
        "UPDATE users SET client_salt = ?, kdf_iterations = ?, server_salt = ?, auth_hash = ?, updated_at = ? WHERE id = ?"
      ).bind(kdf.clientSalt, kdf.kdfIterations, newServerSalt, newAuthHash, now, user.id)
    );
    // Also those of an app allowed with the old password while this ran: approving one needs
    // the hash this replaces.
    statements.push(endUsersApps(env, user.id));
    // Revoke other devices because their cached vault key is now stale.
    statements.push(
      env.DB.prepare("DELETE FROM sessions WHERE user_id = ? AND id != ?").bind(
        user.id,
        auth.session.id
      )
    );

    await env.DB.batch(statements);
    return jsonResponse({ ok: true, vault_revision: nextRevision });
  }

  if (path === "/api/auth/account" && method === "DELETE") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const body = await readJson<{ auth_key?: unknown }>(request);
    const authKey = typeof body?.auth_key === "string" ? body.auth_key : "";
    const user = await env.DB.prepare("SELECT * FROM users WHERE id = ?")
      .bind(auth.session.user_id)
      .first<UserRow>();
    if (!user || !(await verifyAuthKey(authKey, user.server_salt, user.auth_hash))) {
      return errorResponse(401, "Password is incorrect.");
    }
    await deleteAllUserRelayTunnels(env, user.id);
    await env.DB.batch([
      env.DB.prepare("DELETE FROM sessions WHERE user_id = ?").bind(user.id),
      env.DB.prepare("DELETE FROM sync_vaults WHERE user_id = ?").bind(user.id),
      endUsersApps(env, user.id),
      env.DB.prepare("DELETE FROM users WHERE id = ?").bind(user.id),
    ]);
    return jsonResponse({ ok: true }, 200, {
      "Set-Cookie": sessionCookieHeader("", request, 0),
    });
  }

  if (path === "/api/sync/vault" && method === "GET") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    const vault = await env.DB.prepare(
      "SELECT revision, nonce, ciphertext, updated_at FROM sync_vaults WHERE user_id = ?"
    )
      .bind(auth.session.user_id)
      .first<{ revision: number; nonce: string; ciphertext: string; updated_at: number }>();

    if (!vault) {
      return jsonResponse({ revision: 0, nonce: null, ciphertext: null, updated_at: null });
    }
    return jsonResponse(vault);
  }

  if (path === "/api/sync/vault" && method === "PUT") {
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    // A sign-in without Remember me (a public computer) reads the vault and never changes it
    // (the user's decision of December 16, 2026): its settings changes and machine removals
    // stay in that tab.
    if (auth.session.remembered === 0) {
      return errorResponse(
        403,
        "This browser was signed in without Remember me, so it can't change your account."
      );
    }
    const body = await readJson<{
      expected_revision?: unknown;
      nonce?: unknown;
      ciphertext?: unknown;
    }>(request);

    if (
      typeof body?.expected_revision !== "number" ||
      !Number.isInteger(body.expected_revision) ||
      body.expected_revision < 0
    ) {
      return errorResponse(400, "expected_revision must be a non-negative integer.");
    }
    const checked = validateVaultPayload(body.nonce, body.ciphertext);
    if (typeof checked === "string") return errorResponse(400, checked);

    const now = nowSecs();
    const expected = body.expected_revision;
    const nextRevision = expected + 1;

    if (expected === 0) {
      const result = await env.DB.prepare(
        "INSERT OR IGNORE INTO sync_vaults (user_id, revision, nonce, ciphertext, updated_at) " +
          "VALUES (?, 1, ?, ?, ?)"
      )
        .bind(auth.session.user_id, checked.nonce, checked.ciphertext, now)
        .run();
      if ((result.meta?.changes ?? 0) === 1) {
        return jsonResponse({ revision: 1, updated_at: now });
      }
    } else {
      const result = await env.DB.prepare(
        "UPDATE sync_vaults SET revision = ?, nonce = ?, ciphertext = ?, updated_at = ? " +
          "WHERE user_id = ? AND revision = ?"
      )
        .bind(nextRevision, checked.nonce, checked.ciphertext, now, auth.session.user_id, expected)
        .run();
      if ((result.meta?.changes ?? 0) === 1) {
        return jsonResponse({ revision: nextRevision, updated_at: now });
      }
    }

    const latest = await env.DB.prepare(
      "SELECT revision, nonce, ciphertext, updated_at FROM sync_vaults WHERE user_id = ?"
    )
      .bind(auth.session.user_id)
      .first<{ revision: number; nonce: string; ciphertext: string; updated_at: number }>();

    return errorResponse(409, "conflict", {
      revision: latest?.revision ?? 0,
      nonce: latest?.nonce ?? null,
      ciphertext: latest?.ciphertext ?? null,
      updated_at: latest?.updated_at ?? null,
    });
  }

  if (path.startsWith("/api/relay/")) {
    // A linked machine's own relay credential, which works on its relay endpoints alone.
    const machineToken = machineTokenOf(request);
    if (machineToken) return handleMachineRelayApi(request, env, machineToken);
    const auth = await authenticate(request, env.DB);
    if (auth instanceof Response) return auth;
    if (path === "/api/relay/reach" && request.method === "GET") {
      return reachMachines(env, auth.session);
    }
    return handleRelayApi(request, env, auth.session);
  }

  if (path === "/api/apps" || path.startsWith("/api/apps/")) {
    return handleAppsApi(request, env, {
      withinLoginLimit: () => enforceRateLimit(env.DB, "login", clientIp(request), 25, 900),
      userOf: (username, authKey) => userWithPassword(env.DB, username, authKey),
      session: async () => {
        const auth = await authenticate(request, env.DB);
        return auth instanceof Response ? auth : auth.session;
      },
    });
  }

  return errorResponse(404, "Not found.");
}

/** The user of this name whose password this key is made from, or null. */
async function userWithPassword(
  db: D1Database,
  username: unknown,
  authKey: unknown
): Promise<UserRow | null> {
  const name = validateUsername(username);
  if (!name || typeof authKey !== "string") return null;
  const user = await db
    .prepare("SELECT * FROM users WHERE username_lower = ?")
    .bind(name.toLowerCase())
    .first<UserRow>();
  if (!user || !(await verifyAuthKey(authKey, user.server_salt, user.auth_hash))) return null;
  return user;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname.startsWith("/api/")) {
      return handleApi(request, env);
    }
    if (url.pathname === "/mcp") {
      return handleMcp(request, env);
    }
    if (url.pathname.startsWith("/.well-known/")) {
      return wellKnown(request, env);
    }
    if (url.pathname.startsWith("/wasm/")) {
      return serveWasm(request, env.ASSETS);
    }
    return env.ASSETS.fetch(request);
  },
  async scheduled(_controller: unknown, env: Env): Promise<void> {
    await reclaimIdleTunnels(env);
    await deleteExpiredApps(env);
  },
};
