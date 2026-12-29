// Tests of the check whether the Worker reaches machines (relay_reach.ts), run by
// worker.test.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import { api, mockCloudflare, registered, relayEnv } from "./test_support.mjs";

test("a signed-in device sees which of its own machines the Worker reaches", async () => {
  const cloudflare = mockCloudflare();
  const cloudflareFetch = globalThis.fetch;
  try {
    const { env } = relayEnv();
    const { auth } = await registered(env, "reach_owner");
    const other = await registered(env, "reach_other", 3);
    const link = async (auth, machineId, name) => {
      const linked = await api(env, "POST", "/api/relay/tunnels/ensure", { machine_id: machineId, name, port: 7400 }, auth);
      assert.equal(linked.status, 200);
      return linked.json.hostname;
    };
    const mac = await link(auth, "mac-1234", "MacBook");
    const box = await link(auth, "box-1234", "devbox");
    await link(other.auth, "not-mine", "Theirs");

    const asked = [];
    globalThis.fetch = async (input, init = {}) => {
      const url = new URL(input);
      asked.push({ host: url.hostname, path: url.pathname, headers: init.headers, redirect: init.redirect });
      if (url.hostname === mac) return new Response("Not found", { status: 404 });
      throw new Error("no route");
    };

    const signedOut = await api(env, "GET", "/api/relay/reach");
    assert.equal(signedOut.status, 401);
    assert.equal(asked.length, 0);

    const reached = await api(env, "GET", "/api/relay/reach", undefined, auth);
    assert.equal(reached.status, 200);
    const byName = Object.fromEntries(reached.json.machines.map((machine) => [machine.name, machine]));
    assert.deepEqual(Object.keys(byName).sort(), ["MacBook", "devbox"]);
    assert.equal(byName.MacBook.status, 404);
    assert.equal(byName.MacBook.answer, "Not found");
    assert.equal(typeof byName.MacBook.milliseconds, "number");
    assert.equal(byName.devbox.status, null);
    assert.equal(byName.devbox.answer, "no route");

    // Only the account's machines are asked, for `/`, with nothing of the account's along.
    assert.deepEqual(asked.map((ask) => ask.host).sort(), [mac, box].sort());
    for (const ask of asked) {
      assert.equal(ask.path, "/");
      assert.equal(ask.headers, undefined);
      assert.equal(ask.redirect, "manual");
    }
  } finally {
    globalThis.fetch = cloudflareFetch;
    cloudflare.restore();
  }
});
