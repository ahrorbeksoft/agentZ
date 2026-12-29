// The page that lets an app in derives the same key as the app does. The app's side of the
// written-down vector is `derived_keys_match_the_sign_in_pages` in `user_account/tests.rs`.
import test from "node:test";
import assert from "node:assert/strict";
import { authKey } from "./derive.js";

test("a password makes the key the app makes of it", async () => {
  const key = await authKey("correct horse ünï", "AAECAwQFBgcICQoLDA0ODw==", 200000);
  assert.equal(key, "fpwZkh7HTW6zCn/m8W/n8LPZMcekwjqv+Md8XfAukhg=");
});
