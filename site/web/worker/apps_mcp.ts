// agentZ's tools for connected apps, at `/mcp`: Claude Code, Codex, claude.ai, ChatGPT and any
// MCP client call them with a token the user let them have (apps_oauth.ts). The Worker finds
// the machine a call is for, signs a credential for that one call, sends it down the machine's
// Cloud Relay tunnel and passes the answer back. The machine checks the credential and decides
// by itself what the app may do (`agentz_server`'s `network/app_calls.rs`).
//
// - Calls and answers pass through memory only: none of either is stored, logged or put in an
//   error's words.
// - `/mcp` reads no cookie and answers JSON alone, one plain answer to each request: apps give
//   up on an answer after about a minute, so nothing is streamed.
// - The tools are a file the server's own tests write (app_tools.json), so an app sees them
//   with every machine asleep. It sees the same ones at each level, as some keep the first list
//   they got; the machine refuses what its level doesn't have.

import appTools from "./app_tools.json" with { type: "json" };
import { appOfAccessToken } from "./apps_tokens.ts";
import { bodyWithin, connectedAppsOn, UNUSED_SECS } from "./apps_oauth.ts";
import { errorResponse, nowSecs } from "./http.ts";
import type { Env } from "./index.ts";
import { signAppCall, signingKey } from "./relay_access.ts";

const VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26"];
/** The pages that may call: the web apps that do, in case one does so from its page. */
const PAGES = new Set(["https://claude.ai", "https://claude.com", "https://chatgpt.com"]);
/** A machine takes calls of up to 1 MB (`MAX_BODY`). */
const MAX_BODY_BYTES = 1024 * 1024;
/** Far more than a machine's answers have (`MAX_APP_ANSWER_CHARS`), JSON's escapes included. */
const MAX_ANSWER_BYTES = 1024 * 1024;
const MAX_ANSWER_CHARS = 50_000;
/** A machine answers within 50 seconds. */
const CALL_TIMEOUT_MS = 55_000;
const EVERYWHERE_TIMEOUT_MS = 10_000;
/** A machine beats every minute, which may be written down only every ten. */
const ONLINE_SECS = 15 * 60;
const USED_REFRESH_SECS = 60;

const TOOL_NAME_RE = /^[A-Za-z0-9_-]{1,64}$/;

type Goes = "worker" | "one" | "all" | "any";

interface App {
  id: string;
  user_id: string;
  name: string;
  access: string;
}

interface Machine {
  machine_id: string;
  machine: string;
  hostname: string;
  tunnel_id: string | null;
  last_seen_at: number;
  apps: number | null;
}

/** MCP's `CallToolResult`, as machines answer and as apps read it. */
interface ToolResult {
  content: { type: "text"; text: string }[];
  isError: boolean;
}

/** An answer, or that none came: then it isn't known whether the machine did it. */
type Reached = { result: ToolResult } | { unreached: string };

function said(value: unknown): ToolResult {
  const text = typeof value === "string" ? value : JSON.stringify(value, null, 2);
  return { content: [{ type: "text", text }], isError: false };
}

function refused(why: string): ToolResult {
  return { content: [{ type: "text", text: why }], isError: true };
}

function rpc(id: unknown, answer: { result: unknown } | { error: { code: number; message: string } }): Response {
  return Response.json(
    { jsonrpc: "2.0", id: id ?? null, ...answer },
    { headers: { "Cache-Control": "no-store" } }
  );
}

function signIn(request: Request, sentToken: boolean): Response {
  const origin = new URL(request.url).origin;
  const response = errorResponse(401, "Sign in with your agentZ account.");
  response.headers.set(
    "WWW-Authenticate",
    `Bearer resource_metadata="${origin}/.well-known/oauth-protected-resource/mcp", scope="agentz"` +
      (sentToken ? ', error="invalid_token"' : "")
  );
  return response;
}

export async function handleMcp(request: Request, env: Env): Promise<Response> {
  if (!connectedAppsOn(env)) return errorResponse(404, "Not found.");
  const page = request.headers.get("Origin");
  if (page !== null && !PAGES.has(page)) {
    console.warn(`refused /mcp for a page at ${page.slice(0, 200)}`);
    return errorResponse(403, "This page can't use agentZ.");
  }
  const token = request.headers.get("Authorization")?.match(/^Bearer +(\S+)$/i)?.[1];
  const now = nowSecs();
  const id = await appOfAccessToken(env, token, now);
  const found = id ? await appAndMachines(env, id, now) : null;
  // Also for GET, by which some apps look for where to sign in.
  if (!found) return signIn(request, token !== undefined);
  if (request.method !== "POST") {
    const response = errorResponse(405, "Use POST.");
    response.headers.set("Allow", "POST");
    return response;
  }

  const text = await bodyWithin(request, MAX_BODY_BYTES);
  if (text === null) return errorResponse(413, "That's over 1 MB.");
  let message: { id?: unknown; method?: unknown; params?: Record<string, unknown> };
  try {
    message = JSON.parse(text);
  } catch {
    return rpc(null, { error: { code: -32700, message: "That isn't JSON." } });
  }
  if (!message || typeof message !== "object" || Array.isArray(message)) {
    return rpc(null, { error: { code: -32600, message: "Send one request at a time." } });
  }
  // A notification, or an answer to a request agentZ never sends.
  if (message.id === undefined || message.id === null || typeof message.method !== "string") {
    return new Response(null, { status: 202 });
  }
  const params = message.params ?? {};
  switch (message.method) {
    case "initialize":
      return rpc(message.id, {
        result: {
          protocolVersion: VERSIONS.find((version) => version === params.protocolVersion) ?? VERSIONS[0],
          capabilities: { tools: { listChanged: false } },
          serverInfo: { name: "agentz", title: "agentZ", version: "1" },
          instructions: appTools.instructions,
        },
      });
    case "ping":
      return rpc(message.id, { result: {} });
    case "tools/list":
      return rpc(message.id, { result: { tools: appTools.tools } });
    case "tools/call": {
      const { name, arguments: given } = params;
      if (typeof name !== "string" || (given !== undefined && !isObject(given))) {
        return rpc(message.id, { error: { code: -32602, message: "Name a tool, with its arguments as an object." } });
      }
      const result = await callTool(env, found.app, found.machines, name, given ?? {});
      return rpc(message.id, { result });
    }
    default:
      return rpc(message.id, { error: { code: -32601, message: "Method not found" } });
  }
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * The approval and the account's machines, read afresh for each request: one removed, or let do
 * less, is so at once.
 */
async function appAndMachines(
  env: Env,
  id: string,
  now: number
): Promise<{ app: App; machines: Machine[] } | null> {
  const { results } = await env.DB.prepare(
    "SELECT a.id, a.user_id, a.name, a.access, a.last_used_at, t.machine_id, t.name AS machine, " +
      "t.hostname, t.tunnel_id, t.last_seen_at, t.apps FROM connected_apps a " +
      "LEFT JOIN relay_tunnels t ON t.user_id = a.user_id " +
      "WHERE a.id = ? AND a.refresh_family IS NOT NULL AND a.expires_at > ? ORDER BY t.last_seen_at DESC"
  )
    .bind(id, now)
    .all<App & Machine & { last_used_at: number | null }>();
  const app = results[0];
  if (!app) return null;
  if (now - (app.last_used_at ?? 0) >= USED_REFRESH_SECS) {
    await env.DB.prepare("UPDATE connected_apps SET last_used_at = ?, expires_at = ? WHERE id = ?")
      .bind(now, now + UNUSED_SECS, app.id)
      .run();
  }
  return { app, machines: results.filter((row) => row.machine_id !== null) };
}

const TURN_ON_RELAY =
  "No machine is linked to this agentZ account. The user can turn on Cloud Relay in agentZ, in " +
  "Settings › Sharing.";

function ago(seconds: number): string {
  const units: [number, string][] = [
    [24 * 60 * 60, "day"],
    [60 * 60, "hour"],
    [60, "minute"],
  ];
  for (const [length, unit] of units) {
    const count = Math.floor(seconds / length);
    if (count >= 1) return `${count} ${unit}${count === 1 ? "" : "s"} ago`;
  }
  return "just now";
}

/** Why a machine can't be asked, by what its heartbeats said; null when it can. */
function whyNot(machine: Machine): string | null {
  const unseen = nowSecs() - machine.last_seen_at;
  if (machine.tunnel_id === null || unseen > ONLINE_SECS) {
    return `${machine.machine} is offline. Last seen ${ago(unseen)}.`;
  }
  if (machine.apps === null) {
    return `${machine.machine} runs an older agentZ. Update it in Settings › Machines.`;
  }
  if (machine.apps === 0) return letsNoneIn(machine);
  return null;
}

function letsNoneIn(machine: Machine): string {
  return `${machine.machine} lets no connected apps in. The user can change that in Settings › Sharing.`;
}

/** The machines by name, and by id too where two share one. */
function listed(machines: Machine[]): string {
  const sharesName = (machine: Machine) =>
    machines.some((other) => other !== machine && other.machine.toLowerCase() === machine.machine.toLowerCase());
  return machines
    .map((machine) => (sharesName(machine) ? `${machine.machine} (${machine.machine_id})` : machine.machine))
    .join(", ");
}

/** The machine a call names, by its id or its name, or the only one there is. */
function pick(machines: Machine[], asked: unknown): Machine | string {
  if (machines.length === 0) return TURN_ON_RELAY;
  if (asked === undefined || asked === null || asked === "") {
    if (machines.length === 1) return machines[0];
    return `Say which machine: ${listed(machines)}.`;
  }
  const name = String(asked).trim().toLowerCase();
  const byId = machines.find((machine) => machine.machine_id.toLowerCase() === name);
  if (byId) return byId;
  const named = machines.filter((machine) => machine.machine.toLowerCase() === name);
  if (named.length === 1) return named[0];
  if (named.length === 0) return `There is no such machine. Machines: ${listed(machines)}.`;
  const ids = named.map((machine) => machine.machine_id).join(", ");
  return `Several machines are named ${named[0].machine}. Pass the id of one: ${ids}.`;
}

async function callTool(
  env: Env,
  app: App,
  machines: Machine[],
  tool: string,
  given: Record<string, unknown>
): Promise<ToolResult> {
  const { machine: asked, ...rest } = given;
  if (!TOOL_NAME_RE.test(tool)) return refused("There is no tool of that name.");
  const goes = (appTools.goes as Record<string, Goes>)[tool];
  if (goes === "worker") return said(machineList(machines));
  if (goes === "all" && (asked === undefined || asked === null)) {
    return callEverywhere(env, app, machines, tool, rest);
  }
  if ((goes === "any" || goes === undefined) && (asked === undefined || asked === null)) {
    return callAny(env, app, machines, tool, rest, goes === "any");
  }
  const machine = pick(machines, asked);
  if (typeof machine === "string") return refused(machine);
  const why = whyNot(machine);
  if (why) return refused(why);
  const reached = await send(env, app, machine, tool, rest, CALL_TIMEOUT_MS);
  if ("unreached" in reached) return refused(reached.unreached);
  await noteMachine(env, app, machine);
  return reached.result;
}

function machineList(machines: Machine[]): unknown {
  return {
    machines: machines.map((machine) => ({
      name: machine.machine,
      id: machine.machine_id,
      online: machine.tunnel_id !== null && nowSecs() - machine.last_seen_at <= ONLINE_SECS,
      lastSeen: new Date(machine.last_seen_at * 1000).toISOString(),
      letsAppsIn: (machine.apps ?? 0) > 0,
      ...(whyNot(machine) ? { note: whyNot(machine) } : {}),
    })),
    note:
      machines.length === 0
        ? TURN_ON_RELAY
        : "A machine with Cloud Relay off isn't known to the account, so it isn't listed.",
  };
}

/**
 * Asks a machine that's there, for what each answers the same. Another is tried when one
 * didn't answer, only for what changes nothing.
 */
async function callAny(
  env: Env,
  app: App,
  machines: Machine[],
  tool: string,
  given: Record<string, unknown>,
  tryNext: boolean
): Promise<ToolResult> {
  const there = machines.filter((machine) => whyNot(machine) === null);
  let why = machines.map(whyNot).filter(Boolean).join(" ") || TURN_ON_RELAY;
  for (const machine of tryNext ? there : there.slice(0, 1)) {
    const reached = await send(env, app, machine, tool, given, EVERYWHERE_TIMEOUT_MS);
    if ("result" in reached) return reached.result;
    why = reached.unreached;
  }
  return refused(why);
}

/** Asks every machine side by side, each with its own answer or why it has none. */
async function callEverywhere(
  env: Env,
  app: App,
  machines: Machine[],
  tool: string,
  given: Record<string, unknown>
): Promise<ToolResult> {
  if (machines.length === 0) return refused(TURN_ON_RELAY);
  if (given.cursor !== undefined) {
    return refused("A cursor is one machine's: pass the machine it came from.");
  }
  const answers = await Promise.all(
    machines.map(async (machine) => {
      const from = { machine: machine.machine, machineId: machine.machine_id };
      const why = whyNot(machine);
      if (why) return { ...from, error: why };
      const reached = await send(env, app, machine, tool, given, EVERYWHERE_TIMEOUT_MS);
      if ("unreached" in reached) return { ...from, error: reached.unreached };
      const { content, isError } = reached.result;
      let answer: unknown;
      try {
        answer = JSON.parse(content[0].text);
      } catch {
        answer = content[0].text;
      }
      if (isError) return { ...from, error: isObject(answer) ? answer.message : answer };
      return { ...from, ...(isObject(answer) ? answer : { answer }), ...from };
    })
  );
  // Together they can be more than an app takes: the longest is then asked for by itself.
  const length = (answer: unknown) => JSON.stringify(answer, null, 2).length;
  while (length({ machines: answers }) > MAX_ANSWER_CHARS) {
    const longest = answers.reduce((a, b) => (length(a) >= length(b) ? a : b));
    if ("error" in longest) break;
    answers[answers.indexOf(longest)] = {
      machine: longest.machine,
      machineId: longest.machineId,
      error: "Its answer is too long beside the others. Ask it alone, with machine.",
    };
  }
  return said({ machines: answers });
}

/** Sends one call to one machine, once. */
async function send(
  env: Env,
  app: App,
  machine: Machine,
  tool: string,
  given: Record<string, unknown>,
  timeout: number
): Promise<Reached> {
  const key = await signingKey(env);
  const unreached = { unreached: `${machine.machine} didn't answer.` };
  if (!key) return unreached;
  let status: number;
  let answer: unknown;
  try {
    const response = await fetch(`https://${machine.hostname}/app/call`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${await signAppCall(key, app, machine.machine_id, nowSecs())}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ tool, arguments: given }),
      // An answer from elsewhere is none of the machine's, and would get its credential.
      redirect: "manual",
      signal: AbortSignal.timeout(timeout),
    });
    status = response.status;
    // Cloudflare's own, at once, while no tunnel of the machine's is up: it's asleep or off.
    if (status === 530) return { unreached: `${machine.machine} is offline.` };
    // A 403 with a page is Cloudflare's bot check on the zone, never the machine's switch.
    if (status === 403 && response.headers.get("Content-Type")?.startsWith("text/html")) {
      return { unreached: `Cloudflare stopped the call before it got to ${machine.machine}.` };
    }
    answer = JSON.parse((await bodyWithin(response, MAX_ANSWER_BYTES)) ?? "null");
  } catch {
    return unreached;
  }
  if (status === 200 && isToolResult(answer)) {
    return { result: { content: answer.content, isError: answer.isError } };
  }
  if (status === 403) return { result: refused(letsNoneIn(machine)) };
  if (status === 401) {
    return {
      result: refused(
        `${machine.machine} didn't take the call. Its clock may be off, or its Cloud Relay was just turned off.`
      ),
    };
  }
  const why = isObject(answer) && typeof answer.error === "string" ? answer.error : null;
  if (why && (status === 400 || status === 413 || status === 429)) return { result: refused(why) };
  return unreached;
}

function isToolResult(answer: unknown): answer is ToolResult {
  return (
    isObject(answer) &&
    typeof answer.isError === "boolean" &&
    Array.isArray(answer.content) &&
    answer.content.length > 0 &&
    answer.content.every(
      (item) => isObject(item) && item.type === "text" && typeof item.text === "string"
    )
  );
}

/** Notes the machine an app last used, for the user's list of apps. */
async function noteMachine(env: Env, app: App, machine: Machine): Promise<void> {
  await env.DB.prepare(
    "UPDATE connected_apps SET last_machine = ?1 WHERE id = ?2 AND last_machine IS NOT ?1"
  )
    .bind(machine.machine, app.id)
    .run();
}
