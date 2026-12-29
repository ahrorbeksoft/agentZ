// The key the account's password makes, derived as the app does (`user_account/crypto.rs`):
// PBKDF2-HMAC-SHA256 of the password, then SHA-256 of that under the login key's own name. Only
// this key leaves the page, never the password, nor the key that opens the account's vault.

function fromBase64(text) {
  return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

export async function authKey(password, saltBase64, iterations) {
  const encoder = new TextEncoder();
  const base = await crypto.subtle.importKey("raw", encoder.encode(password), "PBKDF2", false, [
    "deriveBits",
  ]);
  const master = new Uint8Array(
    await crypto.subtle.deriveBits(
      { name: "PBKDF2", hash: "SHA-256", salt: fromBase64(saltBase64), iterations },
      base,
      256,
    ),
  );
  const label = encoder.encode("agentz-auth-v1:");
  const named = new Uint8Array(label.length + master.length);
  named.set(label);
  named.set(master, label.length);
  const key = new Uint8Array(await crypto.subtle.digest("SHA-256", named));
  return btoa(String.fromCharCode(...key));
}
