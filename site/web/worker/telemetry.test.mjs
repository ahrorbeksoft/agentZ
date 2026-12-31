// Usage telemetry: what an app's report counts for, and who may read the numbers.
import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import worker from "./index.ts";
import { api, makeEnv } from "./test_support.mjs";

const TEAM = "team.cloudflareaccess.com";
const AUDIENCE = "telemetry-aud";
const { privateKey, publicKey } = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 });

function accessToken(claims = {}, key = privateKey) {
  const part = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const body = { aud: [AUDIENCE], iss: `https://${TEAM}`, exp: Date.now() / 1000 + 60, ...claims };
  const signed = `${part({ alg: "RS256", kid: "key-1" })}.${part(body)}`;
  return `${signed}.${crypto.sign("sha256", Buffer.from(signed), key).toString("base64url")}`;
}

function telemetryEnv() {
  return makeEnv({ ACCESS_TEAM_DOMAIN: TEAM, TELEMETRY_ACCESS_AUD: AUDIENCE });
}

/** Opens a page as a browser Access let in with `token`. */
async function open(env, path, token) {
  const originalFetch = globalThis.fetch;
  globalThis.fetch = async (url) => {
    assert.equal(url, `https://${TEAM}/cdn-cgi/access/certs`);
    const key = { ...publicKey.export({ format: "jwk" }), kid: "key-1", alg: "RS256" };
    return new Response(JSON.stringify({ keys: [key] }));
  };
  try {
    const headers = token ? { "Cf-Access-Jwt-Assertion": token } : {};
    return await worker.fetch(new Request(`https://agent.1lc.uz${path}`, { headers }), env);
  } finally {
    globalThis.fetch = originalFetch;
  }
}

const daysAgo = (days) => new Date(Date.now() - days * 86_400_000).toISOString().slice(0, 10);

function report(env, install, days) {
  return api(env, "POST", "/api/telemetry", {
    install: install.repeat(32),
    days: days.map((day) => ({
      day: daysAgo(0),
      version: "0.9.3",
      platform: "macos-aarch64",
      messages: {},
      ...day,
    })),
  });
}

test("only a sign-in through Access opens the telemetry", async () => {
  const env = telemetryEnv();
  const other = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey;
  for (const [what, token] of [
    ["no token", undefined],
    ["nonsense", "a.b.c"],
    ["another key's", accessToken({}, other)],
    ["another application's", accessToken({ aud: ["other"] })],
    ["another team's", accessToken({ iss: "https://other.cloudflareaccess.com" })],
    ["an ended one", accessToken({ exp: Date.now() / 1000 - 1 })],
  ]) {
    for (const path of ["/telemetry", "/telemetry/data"]) {
      assert.equal((await open(env, path, token)).status, 403, `${what} at ${path}`);
    }
  }
  assert.equal((await open(env, "/telemetry", accessToken())).status, 200);
  // Not set up, it lets nobody in.
  assert.equal((await open(makeEnv(), "/telemetry", accessToken())).status, 403);
});

test("users are counted by the day, week and month they were active in", async () => {
  const env = telemetryEnv();
  await report(env, "a", [{ day: daysAgo(3), messages: { "claude-acp": 2 } }, { version: "0.9.4" }]);
  await report(env, "b", [{ day: daysAgo(1), platform: "web", messages: { "claude-acp": 1, custom: 4 } }]);
  // The day's totals again, with more in them, in place of the first.
  await report(env, "a", [{ version: "0.9.4", messages: { "codex-acp": 5 } }]);
  await report(env, "a", [{ version: "0.9.4", messages: { "codex-acp": 7 } }]);
  // A day from before what an app may report, as the database would have kept it.
  for (const [table, values] of [
    ["telemetry_installs", ["c".repeat(32), daysAgo(20), daysAgo(20)]],
    ["telemetry_days", [daysAgo(20), "c".repeat(32), "0.9.2", "linux-x86_64"]],
  ]) {
    const marks = values.map(() => "?").join(", ");
    await env.DB.prepare(`INSERT INTO ${table} VALUES (${marks})`).bind(...values).run();
  }

  const data = await (await open(env, "/telemetry/data?days=30", accessToken())).json();
  assert.equal(data.days.length, 30);
  assert.equal(data.total, 3);
  const on = (days) => data.days.find(({ day }) => day === daysAgo(days));
  const active = ({ daily, weekly, monthly, added }) => [daily, weekly, monthly, added];
  assert.deepEqual(active(on(0)), [1, 2, 3, 0]);
  assert.deepEqual(active(on(1)), [1, 2, 3, 1]);
  assert.deepEqual(active(on(2)), [0, 1, 2, 0]);
  assert.deepEqual(active(on(20)), [1, 1, 1, 1]);
  assert.equal(on(0).messages, 7);
  assert.deepEqual(data.agents, [
    { name: "claude-acp", users: 2, messages: 3 },
    { name: "codex-acp", users: 1, messages: 7 },
    { name: "custom", users: 1, messages: 4 },
  ]);
  assert.deepEqual(
    data.versions.map(({ name, users }) => [name, users]),
    [["0.9.4", 1], ["0.9.3", 1], ["0.9.2", 1]]
  );
});

test("retention counts who came back in the weeks after their first", async () => {
  const env = telemetryEnv();
  const insert = async (id, first, days) => {
    await env.DB.prepare("INSERT INTO telemetry_installs VALUES (?, ?, ?)")
      .bind(id, daysAgo(first), daysAgo(0))
      .run();
    for (const day of days) {
      await env.DB.prepare("INSERT INTO telemetry_days VALUES (?, ?, '0.9.3', 'web')")
        .bind(daysAgo(day), id)
        .run();
    }
  };
  // Both new on the Monday four weeks before this week's.
  const monday = ((new Date().getUTCDay() + 6) % 7) + 28;
  await insert("a", monday, [monday, monday - 7, monday - 13, monday - 14]);
  await insert("b", monday, [monday, monday - 6, monday - 20]);
  const { retention } = await (await open(env, "/telemetry/data", accessToken())).json();
  assert.equal(retention.length, 1);
  assert.equal(retention[0].week, daysAgo(monday));
  assert.equal(retention[0].size, 2);
  assert.deepEqual(retention[0].returned.slice(0, 2), [1, 2]);
  // Those new at the end of that week haven't finished their fourth.
  assert.equal(retention[0].returned[3], null);
});

test("a report that isn't one is refused whole", async () => {
  const env = telemetryEnv();
  for (const day of [
    { day: daysAgo(9) },
    { day: daysAgo(-3) },
    { version: "<script>" },
    { platform: "toaster" },
    { messages: { "/Users/someone/agent": 1 } },
    { messages: { custom: -1 } },
  ]) {
    assert.equal((await report(env, "a", [{}, day])).status, 400, JSON.stringify(day));
  }
  assert.equal((await api(env, "POST", "/api/telemetry", { install: "me", days: [] })).status, 400);
  const { total } = await (await open(env, "/telemetry/data", accessToken())).json();
  assert.equal(total, 0);
});
