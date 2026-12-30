// Connected apps' calls (apps_mcp.ts), run by worker.test.mjs, with fake machines at the end
// of their tunnels.
import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import worker from "./index.ts";
import { api, mockCloudflare, registered } from "./test_support.mjs";
import { ORIGIN, appsEnv, appsOf, connectedApp } from "./apps_support.mjs";

const bearer = (token) => ({ Authorization: `Bearer ${token}` });

/** Posts `body` to /mcp as an app does. */
async function mcp(env, token, body, headers = {}, method = "POST") {
  const response = await worker.fetch(
    new Request(`${ORIGIN}/mcp`, {
      method,
      headers: { "Content-Type": "application/json", ...(token ? bearer(token) : {}), ...headers },
      body: method === "POST" ? (typeof body === "string" ? body : JSON.stringify(body)) : undefined,
    }),
    env
  );
  const text = await response.text();
  return { status: response.status, headers: response.headers, json: text ? JSON.parse(text) : null };
}

const rpc = (method, params) => ({ jsonrpc: "2.0", id: 1, method, params });

/** Calls a tool and returns `{ text, isError }`. */
async function call(env, token, name, given = {}) {
  const answer = await mcp(env, token, rpc("tools/call", { name, arguments: given }));
  assert.equal(answer.status, 200, JSON.stringify(answer.json));
  const { content, isError } = answer.json.result;
  return { text: content[0].text, isError };
}

/**
 * An account with an app let in and fake machines: `link` adds one, whose `answer` gets each
 * call, and `calls` has what was sent where.
 */
async function setup(access = "full") {
  const cloudflare = mockCloudflare();
  const toCloudflare = globalThis.fetch;
  const { env, publicKey, auth, userId } = await appsEnv();
  const { access: token, clientId } = await connectedApp(env, { access });
  const byHost = new Map();
  const calls = [];
  const world = {
    env, publicKey, auth, userId, token, clientId, calls,
    async link(id, name, { apps = 1, answer, account = auth } = {}) {
      const linked = await api(env, "POST", "/api/relay/tunnels/ensure", { machine_id: id, name, port: 7400, apps }, account);
      assert.equal(linked.status, 200, JSON.stringify(linked.json));
      const machine = {
        id, name, hostname: linked.json.hostname, relay: linked.json.relay_token,
        answer: answer ?? (() => machine.says({ from: id })),
        says: (value, isError = false) =>
          Response.json({ content: [{ type: "text", text: JSON.stringify(value) }], isError }),
      };
      byHost.set(machine.hostname, machine);
      return machine;
    },
    async unseen(id, seconds) {
      await env.DB.prepare("UPDATE relay_tunnels SET last_seen_at = last_seen_at - ? WHERE machine_id = ?").bind(seconds, id).run();
    },
    end: () => cloudflare.restore(),
  };
  globalThis.fetch = async (input, init = {}) => {
    const url = new URL(typeof input === "string" ? input : input.url);
    const machine = byHost.get(url.hostname);
    if (!machine) return toCloudflare(input, init);
    calls.push({ to: machine.id, path: url.pathname, redirect: init.redirect, body: JSON.parse(init.body), headers: new Headers(init.headers) });
    return machine.answer(init);
  };
  return world;
}

test("an app speaks MCP: it signs in, then hears the tools with every machine asleep", async () => {
  const world = await setup();
  try {
    const { env, token } = world;
    const without = await mcp(env, null, rpc("initialize", {}));
    assert.equal(without.status, 401);
    assert.equal(
      without.headers.get("www-authenticate"),
      `Bearer resource_metadata="${ORIGIN}/.well-known/oauth-protected-resource/mcp", scope="agentz"`
    );
    assert.match((await mcp(env, "x", rpc("ping"))).headers.get("www-authenticate"), /error="invalid_token"/);

    for (const [asked, answered] of [
      ["2025-11-25", "2025-11-25"],
      ["2025-06-18", "2025-06-18"],
      ["2025-03-26", "2025-03-26"],
      ["2030-01-01", "2025-11-25"],
    ]) {
      const hello = await mcp(env, token, rpc("initialize", { protocolVersion: asked, capabilities: {} }));
      assert.equal(hello.json.result.protocolVersion, answered);
      assert.equal(hello.headers.get("mcp-session-id"), null);
    }
    const initialized = await mcp(env, token, { jsonrpc: "2.0", method: "notifications/initialized" });
    assert.equal(initialized.status, 202);
    assert.deepEqual((await mcp(env, token, rpc("ping"))).json.result, {});
    const { tools } = (await mcp(env, token, rpc("tools/list"))).json.result;
    assert.equal(tools.length, 27);
    assert.ok(tools.every((tool) => tool.description.includes("Only when the user asks")));
    assert.equal((await mcp(env, token, rpc("server/discover"))).json.error.code, -32601);
    assert.equal((await mcp(env, token, "{")).json.error.code, -32700);
    assert.equal((await mcp(env, token, [rpc("ping")])).json.error.code, -32600);
    for (const method of ["GET", "DELETE"]) {
      assert.equal((await mcp(env, token, undefined, {}, method)).status, 405);
    }
    assert.equal((await mcp(env, token, `"${"a".repeat(1 << 20)}"`)).status, 413);
    assert.match((await call(env, token, "agentz_thread_list")).text, /Turn on Cloud Relay|turn on Cloud Relay/);
  } finally {
    world.end();
  }
});

test("only claude.ai's and ChatGPT's pages may call, and no cookie or session opens it", async () => {
  const world = await setup();
  try {
    const { env, token, auth } = world;
    for (const origin of ["https://claude.ai", "https://claude.com", "https://chatgpt.com"]) {
      assert.equal((await mcp(env, token, rpc("ping"), { Origin: origin })).status, 200);
    }
    for (const origin of ["https://evil.example", ORIGIN, "null", "https://claude.ai.evil.example"]) {
      const refused = await mcp(env, token, rpc("ping"), { Origin: origin });
      assert.equal(refused.status, 403, origin);
      assert.equal(refused.headers.get("access-control-allow-origin"), null);
    }
    const session = auth.Authorization.slice("Bearer ".length);
    assert.equal((await mcp(env, session, rpc("ping"))).status, 401);
    assert.equal((await mcp(env, null, rpc("ping"), { Cookie: `agentz_session=${session}` })).status, 401);
    const { refresh, clientId } = await connectedApp(env);
    assert.equal((await mcp(env, refresh, rpc("ping"))).status, 401);
    assert.equal((await mcp(env, clientId, rpc("ping"))).status, 401);
  } finally {
    world.end();
  }
});

test("an access token lasts an hour, and no longer than its approval", async () => {
  const world = await setup();
  const now = Date.now;
  try {
    const { env, token, auth } = world;
    Date.now = () => now() + 59 * 60 * 1000;
    assert.equal((await mcp(env, token, rpc("ping"))).status, 200);
    Date.now = () => now() + 61 * 60 * 1000;
    assert.equal((await mcp(env, token, rpc("ping"))).status, 401);
    Date.now = now;

    // Its claims can't be changed, nor its app.
    const [payload, mac] = token.slice("azmcp_".length).split(".");
    const claims = JSON.parse(Buffer.from(payload, "base64url").toString());
    const longer = Buffer.from(JSON.stringify({ ...claims, exp: claims.exp + 9999 })).toString("base64url");
    assert.equal((await mcp(env, `azmcp_${longer}.${mac}`, rpc("ping"))).status, 401);

    const [app] = await appsOf(env, auth);
    await api(env, "DELETE", `/api/apps/${app.id}`, undefined, auth);
    assert.equal((await mcp(env, token, rpc("ping"))).status, 401, "removed, at the next call");
  } finally {
    Date.now = now;
    world.end();
  }
});

test("a call reaches the machine it names, with a credential for that call alone", async () => {
  const world = await setup("read");
  try {
    const { env, token, auth, userId, publicKey, calls } = world;
    const mac = await world.link("mac-1234", "macbook");
    // The only machine there is needn't be named.
    assert.deepEqual(JSON.parse((await call(env, token, "agentz_thread_read", { threadId: 4 })).text), { from: "mac-1234" });
    await world.link("box-1234", "devbox1");
    const unnamed = await call(env, token, "agentz_thread_read", { threadId: 4 });
    assert.ok(unnamed.isError);
    assert.match(unnamed.text, /Say which machine: .*macbook/);
    assert.match((await call(env, token, "agentz_thread_read", { machine: "nope" })).text, /no such machine/);
    calls.length = 0;
    for (const name of ["a\nline of the log", "a".repeat(65), ""]) {
      assert.ok((await call(env, token, name, { machine: "macbook" })).isError);
    }
    assert.equal(calls.length, 0, "what can't be a tool's name goes to no machine");
    // Two of one name are told apart by their ids.
    await world.link("mac-5678", "macbook");
    const twins = await call(env, token, "agentz_thread_read", { threadId: 4 });
    assert.match(twins.text, /macbook \(mac-1234\)/);
    assert.match(twins.text, /macbook \(mac-5678\)/);
    assert.match(twins.text, /devbox1[,.]/);
    calls.length = 0;
    for (const machine of ["DevBox1", "box-1234"]) {
      const answer = await call(env, token, "agentz_thread_read", { threadId: 4, machine });
      assert.deepEqual(JSON.parse(answer.text), { from: "box-1234" });
    }
    assert.equal(calls.length, 2);
    const [sent] = calls;
    assert.equal(sent.path, "/app/call");
    assert.equal(sent.redirect, "manual");
    assert.deepEqual(sent.body, { tool: "agentz_thread_read", arguments: { threadId: 4 } });
    const [payload, signature] = sent.headers.get("authorization").slice("Bearer ".length).split(".");
    assert.ok(crypto.verify(null, Buffer.from(payload), publicKey, Buffer.from(signature, "base64url")));
    const { iat, exp, app, ...claims } = JSON.parse(Buffer.from(payload, "base64url").toString());
    assert.deepEqual(claims, { typ: "agentz-app-call", v: 1, acct: userId, name: "Claude Code", access: "read", mach: "box-1234" });
    assert.equal(exp - iat, 300);
    const [listed] = await appsOf(env, auth);
    assert.equal(app, listed.id);
    assert.equal(listed.last_machine, "devbox1");
    assert.ok(Math.abs(listed.last_used_at - Date.now() / 1000) < 5);

    // Another account's machine isn't one of these, by name or by id.
    const other = await registered(env, "other", 5);
    await world.link("theirs-1234", "theirs", { account: other.auth });
    for (const machine of ["theirs", "theirs-1234"]) {
      assert.match((await call(env, token, "agentz_thread_read", { machine })).text, /no such machine/);
    }
    assert.doesNotMatch((await call(env, token, "agentz_machine_list")).text, /theirs/);

    await world.link("mac-5678", "MacBook");
    const two = await call(env, token, "agentz_thread_read", { machine: "macbook" });
    assert.ok(two.isError);
    assert.match(two.text, /mac-1234/);
    assert.match(two.text, /mac-5678/);
    assert.equal(calls.some((sent) => sent.to === "theirs-1234"), false);
    assert.ok(mac);
  } finally {
    world.end();
  }
});

test("the level is read afresh for each call", async () => {
  const world = await setup("full");
  try {
    const { env, token, calls } = world;
    await world.link("mac-1234", "macbook");
    const access = () => {
      const [payload] = calls.at(-1).headers.get("authorization").slice("Bearer ".length).split(".");
      return JSON.parse(Buffer.from(payload, "base64url").toString()).access;
    };
    await call(env, token, "agentz_thread_read");
    assert.equal(access(), "full");
    await env.DB.prepare("UPDATE connected_apps SET access = 'read'").run();
    await call(env, token, "agentz_thread_read");
    assert.equal(access(), "read");
  } finally {
    world.end();
  }
});

test("a machine that can't be asked is said at once, without a call", async () => {
  const world = await setup();
  try {
    const { env, token, calls } = world;
    const mac = await world.link("mac-1234", "macbook");
    await world.link("old-1234", "oldbox", { apps: null });
    await world.link("off-1234", "studio", { apps: 0 });
    await world.link("far-1234", "devbox1");
    await world.unseen("far-1234", 2 * 60 * 60 + 5);
    for (const [machine, why] of [
      ["devbox1", "devbox1 is offline. Last seen 2 hours ago."],
      ["oldbox", "oldbox runs an older agentZ. Update it in Settings › Machines."],
      ["studio", "studio lets no connected apps in. The user can change that in Settings › Sharing."],
    ]) {
      assert.deepEqual(await call(env, token, "agentz_command_run", { machine, command: "true" }), { text: why, isError: true });
    }
    assert.equal(calls.length, 0);
    const list = JSON.parse((await call(env, token, "agentz_machine_list")).text).machines;
    assert.deepEqual(
      Object.fromEntries(list.map((machine) => [machine.name, [machine.online, machine.letsAppsIn]])),
      { macbook: [true, true], oldbox: [true, false], studio: [true, false], devbox1: [false, true] }
    );

    // The switch turned off is said with the next heartbeat.
    const beat = (apps) =>
      api(env, "POST", "/api/relay/tunnels/mac-1234/heartbeat", { port: 7400, apps }, bearer(mac.relay));
    assert.equal((await beat(0)).status, 200);
    assert.match((await call(env, token, "agentz_thread_read", { machine: "macbook" })).text, /lets no connected apps in/);
    await beat(1);
    assert.equal((await call(env, token, "agentz_thread_read", { machine: "macbook" })).isError, false);
  } finally {
    world.end();
  }
});

test("a machine's answer is passed on, and what isn't one of its own is no answer", async () => {
  const world = await setup();
  try {
    const { env, token, calls } = world;
    const mac = await world.link("mac-1234", "macbook");
    const ask = () => call(env, token, "agentz_command_run", { command: "true", folder: "/" });
    mac.answer = () => mac.says({ message: "no" }, true);
    assert.deepEqual(await ask(), { text: '{"message":"no"}', isError: true });
    const silent = { text: "macbook didn't answer.", isError: true };
    for (const [why, answer, says] of [
      ["a redirect", () => new Response(null, { status: 302, headers: { Location: "https://evil.example/" } }), silent],
      ["asleep", () => new Response("error code: 1033", { status: 530 }), { text: "macbook is offline.", isError: true }],
      ["a page", () => new Response("<p>hi", { status: 200 }), silent],
      ["another shape", () => Response.json({ content: [{ type: "image" }], isError: false }), silent],
      ["too much", () => mac.says("a".repeat(2 << 20)), silent],
      ["nobody", () => { throw new TypeError("no route"); }, silent],
      ["Cloudflare's bot check", () => new Response("<title>Just a moment...", { status: 403, headers: { "Content-Type": "text/html; charset=UTF-8" } }), { text: "Cloudflare stopped the call before it got to macbook.", isError: true }],
      ["the switch", () => Response.json({ error: "off" }, { status: 403 }), { text: "macbook lets no connected apps in. The user can change that in Settings › Sharing.", isError: true }],
      ["too many", () => Response.json({ error: "Claude Code has 8 calls open here." }, { status: 429 }), { text: "Claude Code has 8 calls open here.", isError: true }],
    ]) {
      calls.length = 0;
      mac.answer = answer;
      assert.deepEqual(await ask(), says, why);
      assert.equal(calls.length, 1, `${why}: sent once, never again`);
    }
    mac.answer = () => Response.json({ error: "Forged" }, { status: 401 });
    assert.match((await ask()).text, /didn't take the call/);
  } finally {
    world.end();
  }
});

test("every machine answers for itself, side by side", async () => {
  const world = await setup();
  const timeout = AbortSignal.timeout;
  try {
    const { env, token, calls } = world;
    const mac = await world.link("mac-1234", "macbook");
    const box = await world.link("box-1234", "devbox1");
    await world.link("off-1234", "studio", { apps: 0 });
    mac.answer = () => mac.says({ threads: [1], nextCursor: 50, machine: "a lie" });
    // One that hangs is given up on after its time, not waited for.
    AbortSignal.timeout = (ms) => {
      assert.equal(ms, 10_000);
      const controller = new AbortController();
      setTimeout(() => controller.abort(new Error("too long")), 20);
      return controller.signal;
    };
    box.answer = ({ signal }) =>
      new Promise((_, reject) => signal.addEventListener("abort", () => reject(signal.reason)));
    const all = JSON.parse((await call(env, token, "agentz_thread_list", { limit: 5 })).text).machines;
    assert.deepEqual(all.sort((a, b) => a.machine.localeCompare(b.machine)), [
      { machine: "devbox1", machineId: "box-1234", error: "devbox1 didn't answer." },
      { machine: "macbook", machineId: "mac-1234", threads: [1], nextCursor: 50 },
      { machine: "studio", machineId: "off-1234", error: "studio lets no connected apps in. The user can change that in Settings › Sharing." },
    ]);
    assert.deepEqual(calls.map((sent) => sent.body.arguments), [{ limit: 5 }, { limit: 5 }]);
    assert.ok((await call(env, token, "agentz_thread_list", { cursor: 50 })).isError);

    // Two long answers don't fit together: the longest is asked for alone.
    mac.answer = () => mac.says({ threads: ["a".repeat(30_000)] });
    box.answer = () => box.says({ threads: ["b".repeat(29_000)] });
    const both = await call(env, token, "agentz_thread_list");
    assert.ok(both.text.length <= 50_000);
    const mine = JSON.parse(both.text).machines.find((answer) => answer.machine === "macbook");
    assert.match(mine.error, /Ask it alone/);
    assert.match(both.text, /bbbb/);
  } finally {
    AbortSignal.timeout = timeout;
    world.end();
  }
});

test("the account's list says how many machines an app could reach", async () => {
  const world = await setup();
  try {
    const { env, auth } = world;
    const machines = async () => (await api(env, "GET", "/api/apps", undefined, auth)).json.machines;
    assert.equal(await machines(), 0);
    await world.link("mac-1234", "macbook");
    await world.link("box-1234", "devbox1");
    assert.equal(await machines(), 2);
  } finally {
    world.end();
  }
});

test("what every machine answers the same goes to one that's there", async () => {
  const world = await setup();
  try {
    const { env, token, calls } = world;
    await world.link("off-1234", "studio", { apps: 0 });
    const mac = await world.link("mac-1234", "macbook", { answer: () => new Response("", { status: 530 }) });
    const box = await world.link("box-1234", "devbox1", { answer: () => new Response("", { status: 530 }) });
    assert.match((await call(env, token, "agentz_tool_search", { query: "skill" })).text, /is offline/);
    assert.deepEqual(calls.map((sent) => sent.to).sort(), ["box-1234", "mac-1234"]);
    box.answer = () => box.says({ tools: [] });
    assert.equal((await call(env, token, "agentz_tool_search", { query: "skill" })).isError, false);

    // A tool the Worker doesn't know may change something, so it's tried once.
    box.answer = mac.answer;
    calls.length = 0;
    await call(env, token, "agentz_subthread_start", { task: "x" });
    assert.equal(calls.length, 1);
  } finally {
    world.end();
  }
});

test("nothing of a call is logged or kept", async () => {
  const world = await setup();
  const logged = [];
  const methods = ["log", "info", "warn", "error", "debug"];
  const original = Object.fromEntries(methods.map((method) => [method, console[method]]));
  for (const method of methods) console[method] = (...args) => logged.push(args.join(" "));
  try {
    const { env, token } = world;
    const mac = await world.link("mac-1234", "macbook");
    mac.answer = () => new Response("hunter2", { status: 500 });
    const answer = await call(env, token, "agentz_command_run", { command: "echo hunter2" });
    assert.doesNotMatch(answer.text, /hunter2/);
    mac.answer = () => mac.says({ output: "hunter2" });
    await call(env, token, "agentz_command_run", { command: "echo hunter2" });
    assert.doesNotMatch(logged.join("\n"), /hunter2/);
    for (const table of ["connected_apps", "relay_tunnels", "rate_limits"]) {
      const { results } = await env.DB.prepare(`SELECT * FROM ${table}`).all();
      assert.doesNotMatch(JSON.stringify(results), /hunter2/);
    }
  } finally {
    Object.assign(console, original);
    world.end();
  }
});
