// What a connected app may ask for when it signs in (apps_oauth.ts): the rules for the place
// its user is sent back to, its name, and the request the page is opened with. The page sends
// that request here as it got it, so the Worker is the only one that reads it.

import type { Env } from "./index.ts";
import { type Client, clientOf } from "./apps_tokens.ts";

const MAX_REDIRECTS = 10;
const MAX_REDIRECT_CHARS = 512;
const MAX_NAME_CHARS = 60;
/** A registered id carries its redirects, so it's most of this. */
const MAX_QUERY_CHARS = 16 * 1024;
const LOOPBACK = new Set(["localhost", "127.0.0.1", "[::1]"]);
/** A SHA-256 in base64url. */
const CHALLENGE_RE = /^[A-Za-z0-9_-]{43}$/;

/**
 * A redirect an app may name: https, or http on this computer. Apps that return to a scheme of
 * their own can't connect, as any program can claim one.
 */
function redirectUrl(raw: unknown): URL | null {
  if (typeof raw !== "string" || raw.length > MAX_REDIRECT_CHARS) return null;
  // Browsers drop white space and read `\` as `/`, so what's shown could be another place.
  if (!/^[\x21-\x7e]+$/.test(raw) || raw.includes("\\") || raw.includes("#")) return null;
  // Without its slashes a browser may read it as a place on the page's own site.
  if (!/^https?:\/\//i.test(raw)) return null;
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.username || url.password || !url.hostname) return null;
  if (url.protocol === "https:" || isLoopback(url)) return url;
  return null;
}

/** An app on a computer, which listens on a port it finds free as it signs in. */
function isLoopback(url: URL): boolean {
  return url.protocol === "http:" && LOOPBACK.has(url.hostname);
}

/** The redirects of a registration, or null when one of them breaks the rules. */
export function validRedirects(raw: unknown): string[] | null {
  if (!Array.isArray(raw) || raw.length === 0 || raw.length > MAX_REDIRECTS) return null;
  return raw.every((redirect) => redirectUrl(redirect) !== null) ? (raw as string[]) : null;
}

function sameRedirect(registered: string, asked: string): boolean {
  if (registered === asked) return true;
  const [one, other] = [redirectUrl(registered), redirectUrl(asked)];
  if (!one || !other || !isLoopback(one) || !isLoopback(other)) return false;
  one.port = "";
  other.port = "";
  return one.href === other.href;
}

/** An app's own name for itself, without what could change how the line around it reads. */
export function cleanName(raw: unknown): string {
  const text = typeof raw === "string" ? raw : "";
  const cleaned = text
    .replace(/[\p{Zs}\p{Zl}\p{Zp}\t\r\n]+/gu, " ")
    // What draws nothing could hide a name or push words away from it.
    .replace(/[\p{C}\p{Default_Ignorable_Code_Point}\u2800]/gu, "")
    .replace(/(\p{M}{2})\p{M}+/gu, "$1")
    // Claude Code adds what the user called the server it signs in to.
    .replace(/ \(agentz\)\s*$/i, "")
    .replace(/ +/g, " ")
    .trim();
  return Array.from(cleaned).slice(0, MAX_NAME_CHARS).join("").trim() || "An app without a name";
}

export interface AuthorizeRequest {
  client: Client;
  clientId: string;
  redirect: string;
  /** The redirect's host, or 'localhost' for an app on a computer. */
  goesTo: string;
  onComputer: boolean;
  challenge: string;
  state: string | null;
}

export type ReadRequest =
  | { request: AuthorizeRequest }
  /** Said on the page alone: where it would go back to isn't to be trusted. */
  | { refused: string }
  /** Goes back to the app, once the user says so. */
  | { back: string; app: string; says: string };

/** Whether `resource` names this server: it may be missing, or end in a slash. */
export function isOurResource(resource: string | null, origin: string): boolean {
  return resource === null || resource === `${origin}/mcp` || resource === `${origin}/mcp/`;
}

/** The way back to the app with an answer, which always names who answers (RFC 9207). */
export function wayBack(
  redirect: string,
  origin: string,
  state: string | null,
  answer: Record<string, string>
): string {
  const params = new URLSearchParams(answer);
  if (state !== null) params.set("state", state);
  params.set("iss", origin);
  // Appended, so what the app registered comes back letter for letter.
  return `${redirect}${redirect.includes("?") ? "&" : "?"}${params}`;
}

export async function readAuthorizeRequest(
  env: Env,
  origin: string,
  query: unknown
): Promise<ReadRequest> {
  if (typeof query !== "string" || query.length > MAX_QUERY_CHARS) {
    return { refused: "This link isn’t complete. Start again from the app." };
  }
  const params = new URLSearchParams(query);
  // Two of one could be read one way here and another way by the app.
  if (new Set(params.keys()).size !== Array.from(params.keys()).length) {
    return { refused: "This link isn’t right. Start again from the app." };
  }
  const clientId = params.get("client_id") ?? "";
  const client = await clientOf(env, clientId);
  if (!client) {
    return { refused: "agentZ doesn’t know this app. Remove it there, then add it again." };
  }
  const redirect = params.get("redirect_uri") ?? "";
  const url = redirectUrl(redirect);
  if (!url || !client.redirects.some((registered) => sameRedirect(registered, redirect))) {
    return { refused: "This app asks to go back to a place it didn’t name. Don’t go on." };
  }
  const challenge = params.get("code_challenge") ?? "";
  if (params.get("code_challenge_method") !== "S256" || !CHALLENGE_RE.test(challenge)) {
    return { refused: "This app doesn’t protect its sign-in (PKCE), so it can’t connect." };
  }
  const state = params.get("state");
  const refuse = (error: string, says: string): ReadRequest => ({
    back: wayBack(redirect, origin, state, { error, error_description: says }),
    app: client.name,
    says,
  });
  if (params.get("response_type") !== "code") {
    return refuse("unsupported_response_type", "The app asked for a kind of sign-in agentZ doesn’t have.");
  }
  if (!isOurResource(params.get("resource"), origin)) {
    return refuse("invalid_target", "The app asked for something that isn’t agentZ.");
  }
  const onComputer = isLoopback(url);
  return {
    request: {
      client,
      clientId,
      redirect,
      goesTo: onComputer ? "localhost" : url.host,
      onComputer,
      challenge,
      state,
    },
  };
}
