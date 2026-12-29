// What lets a device and a machine in on Cloud Relay (the user's decision of December 16, 2026),
// so that no browser ever holds a long-lived key to a machine:
//
// - **Access credentials**: a device signed in to the account asks for one per machine
//   (`POST /api/relay/access`) and gets `{account, session, machine, expiry}` signed with the
//   Worker's Ed25519 key, good for `ACCESS_TTL_SECS`. The machine's server checks it with the
//   Worker's public key, which it learned when it was linked, and closes the connection once it
//   expires unless it's renewed over that connection with a newer one. Only a live session gets
//   one, so ending a session (End, sign-out, expiry, a password change) locks it out within
//   minutes while the account's other devices keep theirs.
// - **Machine relay credentials**: linking gives the machine's server a random token of its
//   own (`azrelay_…`, kept here as its hash), which works only on that machine's relay
//   endpoints (ensure, heartbeat, unlink) and on nothing of the account's. It's independent of
//   sign-ins, and unlinking (Cloud Relay turned off) deletes it.
//
// The signing key is a secret binding, `RELAY_SIGNING_KEY`: an Ed25519 private key in PKCS #8
// DER, base64. Make one with
//   node -e 'const {privateKey}=require("crypto").generateKeyPairSync("ed25519");process.stdout.write(privateKey.export({type:"pkcs8",format:"der"}).toString("base64"))'
// and set it with `npx wrangler secret put RELAY_SIGNING_KEY` in site/web.

import type { D1Database, Env, SessionRow } from "./index.ts";

/** How long an access credential lets a device in. Renewed well before. */
export const ACCESS_TTL_SECS = 5 * 60;
/** What a machine's relay credential starts with, which tells it apart from a session's. */
export const MACHINE_TOKEN_PREFIX = "azrelay_";
const ACCESS_TYPE = "agentz-relay-access";
const APP_CALL_TYPE = "agentz-app-call";

const encoder = new TextEncoder();

export interface AccessClaims {
  typ: string;
  v: number;
  /** The account's user id. */
  acct: string;
  /** The session it was issued to. */
  sess: string;
  /** The machine it lets in. */
  mach: string;
  iat: number;
  exp: number;
}

export interface SigningKey {
  privateKey: CryptoKey;
  /** The raw 32-byte public key, base64url: what a machine verifies with. */
  publicKey: string;
}

let cachedKey: { source: string; key: SigningKey } | null = null;

export function base64Url(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64(text: string): Uint8Array | null {
  try {
    const binary = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
    const out = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
      out[i] = binary.charCodeAt(i);
    }
    return out;
  } catch {
    return null;
  }
}

/** The Worker's signing key, or null while `RELAY_SIGNING_KEY` isn't set or doesn't parse. */
export async function signingKey(env: Env): Promise<SigningKey | null> {
  const source = env.RELAY_SIGNING_KEY?.trim();
  if (!source) return null;
  if (cachedKey?.source === source) return cachedKey.key;
  const der = fromBase64(source);
  if (!der) return null;
  try {
    // Extractable only to read the public half, which a JWK export carries as `x`.
    const privateKey = await crypto.subtle.importKey("pkcs8", der, { name: "Ed25519" }, true, [
      "sign",
    ]);
    const jwk = (await crypto.subtle.exportKey("jwk", privateKey)) as JsonWebKey;
    if (typeof jwk.x !== "string") return null;
    const key = { privateKey, publicKey: jwk.x };
    cachedKey = { source, key };
    return key;
  } catch {
    return null;
  }
}

/**
 * An access credential: `<claims>.<signature>`, the claims' JSON in base64url and the Ed25519
 * signature of that text, also base64url.
 */
export async function signAccess(
  key: SigningKey,
  session: SessionRow,
  machineId: string,
  now: number
): Promise<{ credential: string; expiresAt: number }> {
  const claims: AccessClaims = {
    typ: ACCESS_TYPE,
    v: 1,
    acct: session.user_id,
    sess: session.id,
    mach: machineId,
    iat: now,
    exp: now + ACCESS_TTL_SECS,
  };
  return { credential: await signed(key, claims), expiresAt: claims.exp };
}

/**
 * A credential for one call of a connected app on one machine (apps_mcp.ts). Its type is
 * another than a device's, so neither passes for the other.
 */
export async function signAppCall(
  key: SigningKey,
  app: { id: string; user_id: string; name: string; access: string },
  machineId: string,
  now: number
): Promise<string> {
  return signed(key, {
    typ: APP_CALL_TYPE,
    v: 1,
    acct: app.user_id,
    app: app.id,
    name: app.name,
    access: app.access,
    mach: machineId,
    iat: now,
    exp: now + ACCESS_TTL_SECS,
  });
}

async function signed(key: SigningKey, claims: object): Promise<string> {
  const payload = base64Url(encoder.encode(JSON.stringify(claims)));
  const signature = await crypto.subtle.sign(
    { name: "Ed25519" },
    key.privateKey,
    encoder.encode(payload)
  );
  return `${payload}.${base64Url(new Uint8Array(signature))}`;
}

async function sha256Base64(input: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(input));
  return base64Url(new Uint8Array(digest));
}

/** A new relay credential for a machine, and the hash kept of it. */
export async function newMachineToken(): Promise<{ token: string; hash: string }> {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  const token = `${MACHINE_TOKEN_PREFIX}${base64Url(bytes)}`;
  return { token, hash: await sha256Base64(token) };
}

/** Whether a request carries a machine's relay credential rather than a session. */
export function machineTokenOf(request: Request): string | null {
  const auth = request.headers.get("Authorization");
  if (!auth?.startsWith(`Bearer ${MACHINE_TOKEN_PREFIX}`)) return null;
  return auth.slice("Bearer ".length).trim();
}

/** The linked machine whose relay credential this is, or null. */
export async function machineFor(
  db: D1Database,
  token: string
): Promise<{ machine_id: string; user_id: string } | null> {
  return db
    .prepare("SELECT machine_id, user_id FROM relay_tunnels WHERE machine_token_hash = ?")
    .bind(await sha256Base64(token))
    .first<{ machine_id: string; user_id: string }>();
}
