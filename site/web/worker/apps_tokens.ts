// The ids and tokens connected apps hold (apps_oauth.ts). Registered client ids and access
// tokens carry what they say and an HMAC over it, so strangers who register store nothing here;
// codes and refresh tokens are random and kept as hashes. The HMAC's key is derived from
// `RELAY_SIGNING_KEY` for this alone, so nothing a stranger names is ever signed with the key
// that opens machines, and each kind is signed under its own name, so none passes for another.

import type { Env } from "./index.ts";
import { base64Url } from "./relay_access.ts";

const ACCESS_PREFIX = "azmcp_";
const REFRESH_PREFIX = "azmcpr_";
const CLIENT_PREFIX = "azapp_";
/** How long an access token works. The app renews it by itself. */
export const ACCESS_TOKEN_SECS = 60 * 60;

type Kind = "client" | "access";

const encoder = new TextEncoder();
let cachedKey: { source: string; key: CryptoKey } | null = null;

async function macKey(env: Env): Promise<CryptoKey | null> {
  const source = env.RELAY_SIGNING_KEY?.trim();
  if (!source) return null;
  if (cachedKey?.source === source) return cachedKey.key;
  const secret = await crypto.subtle.importKey("raw", encoder.encode(source), "HKDF", false, [
    "deriveKey",
  ]);
  const key = await crypto.subtle.deriveKey(
    {
      name: "HKDF",
      hash: "SHA-256",
      salt: new Uint8Array(0),
      info: encoder.encode("agentz-connected-apps-v1"),
    },
    secret,
    { name: "HMAC", hash: "SHA-256", length: 256 },
    false,
    ["sign", "verify"]
  );
  cachedKey = { source, key };
  return key;
}

function decode(text: string): Uint8Array | null {
  if (!/^[A-Za-z0-9_-]+$/.test(text)) return null;
  try {
    return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) =>
      c.charCodeAt(0)
    );
  } catch {
    return null;
  }
}

/** `<prefix><claims>.<mac>`, or null while no signing key is set. */
async function sealed(env: Env, kind: Kind, prefix: string, claims: unknown): Promise<string | null> {
  const key = await macKey(env);
  if (!key) return null;
  const payload = base64Url(encoder.encode(JSON.stringify(claims)));
  const mac = await crypto.subtle.sign("HMAC", key, encoder.encode(`${kind}:${payload}`));
  return `${prefix}${payload}.${base64Url(new Uint8Array(mac))}`;
}

/** The claims of a text `sealed` made as this kind, or null. */
async function opened<T>(env: Env, kind: Kind, prefix: string, text: unknown): Promise<T | null> {
  if (typeof text !== "string" || !text.startsWith(prefix)) return null;
  const [payload, mac, ...rest] = text.slice(prefix.length).split(".");
  if (!payload || !mac || rest.length > 0) return null;
  const key = await macKey(env);
  const macBytes = decode(mac);
  if (!key || !macBytes) return null;
  // Compares in constant time.
  const valid = await crypto.subtle.verify("HMAC", key, macBytes, encoder.encode(`${kind}:${payload}`));
  const bytes = valid ? decode(payload) : null;
  if (!bytes) return null;
  return JSON.parse(new TextDecoder().decode(bytes)) as T;
}

export interface Client {
  name: string;
  redirects: string[];
  /** Tells two registrations of the same app apart: Claude Code on two computers. */
  random: string;
}

export async function newClientId(env: Env, name: string, redirects: string[]): Promise<string | null> {
  const client: Client = { name, redirects, random: randomToken(12) };
  return sealed(env, "client", CLIENT_PREFIX, client);
}

export async function clientOf(env: Env, id: unknown): Promise<Client | null> {
  return opened<Client>(env, "client", CLIENT_PREFIX, id);
}

export async function newAccessToken(env: Env, app: string, now: number): Promise<string | null> {
  return sealed(env, "access", ACCESS_PREFIX, { app, exp: now + ACCESS_TOKEN_SECS });
}

/** The approval an access token was made for, while it hasn't expired. */
export async function appOfAccessToken(env: Env, token: unknown, now: number): Promise<string | null> {
  const claims = await opened<{ app: string; exp: number }>(env, "access", ACCESS_PREFIX, token);
  return claims && claims.exp > now ? claims.app : null;
}

export function randomToken(bytes = 32): string {
  return base64Url(crypto.getRandomValues(new Uint8Array(bytes)));
}

export async function hashed(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(text));
  return base64Url(new Uint8Array(digest));
}

/**
 * The changing part made from `changing` at a time: the same for both when two processes of
 * one app renew at once, and nobody else can work it out.
 */
export async function nextChanging(env: Env, family: string, changing: string, at: number): Promise<string | null> {
  const key = await macKey(env);
  if (!key) return null;
  const mac = await crypto.subtle.sign("HMAC", key, encoder.encode(`refresh:${family}.${changing}.${at}`));
  return base64Url(new Uint8Array(mac));
}

export function refreshToken(family: string, changing: string): string {
  return `${REFRESH_PREFIX}${family}.${changing}`;
}

/** The part of a refresh token that stays, and the part that changes each time. */
export function refreshParts(token: unknown): { family: string; changing: string } | null {
  if (typeof token !== "string" || !token.startsWith(REFRESH_PREFIX)) return null;
  const [family, changing, ...rest] = token.slice(REFRESH_PREFIX.length).split(".");
  return family && changing && rest.length === 0 ? { family, changing } : null;
}
