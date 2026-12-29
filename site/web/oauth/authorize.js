// The page where the user lets an app use agentZ (`worker/apps_oauth.ts`). It's a page of its
// own, not the app, so it shows at once on any computer. The Worker reads the request the app
// opened it with and says what to show; this page only takes the user's choice and password,
// of which nothing but the derived key leaves it, and keeps none of it.

import { authKey } from "./derive.js";

const $ = (id) => document.getElementById(id);

/** What the app keeps in this browser, or null. */
function kept(key) {
  try {
    return JSON.parse(localStorage.getItem(key));
  } catch {
    return null;
  }
}

/** Black or white, whichever reads on `color`. */
function readableOn(color) {
  const canvas = document.createElement("canvas").getContext("2d");
  canvas.fillStyle = color;
  canvas.fillRect(0, 0, 1, 1);
  const [r, g, b] = [...canvas.getImageData(0, 0, 1, 1).data]
    .map((value) => value / 255)
    .map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.3 ? "#131417" : "#ffffff";
}

/** Shows the page in the app's theme, else light or dark as the system is. */
function applyTheme() {
  const root = document.documentElement;
  const theme = kept("agentZ:web-theme");
  const light = theme?.bg
    ? theme.appearance === "light"
    : matchMedia("(prefers-color-scheme: light)").matches;
  root.dataset.appearance = light ? "light" : "dark";
  if (!theme?.bg) return;
  const set = (name, value) => value && root.style.setProperty(name, value);
  set("--bg", theme.bg);
  set("--card", theme.surface ?? theme.panel);
  set("--box", theme.panel);
  set("--field", theme.editor);
  set("--border", theme.border);
  set("--fg", theme.fg);
  set("--muted", theme.muted);
  if (theme.accent) {
    set("--button", theme.accent);
    set("--on-button", readableOn(theme.accent));
  }
}

async function post(path, body) {
  const response = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const answer = await response.json().catch(() => ({}));
  return { ok: response.ok, answer };
}

/** A page with nothing to allow: why, and at most one button. */
function say(title, text, button) {
  $("title").textContent = title;
  $("subtitle").textContent = text;
  $("asked").hidden = true;
  $("allow").hidden = true;
  $("buttons").hidden = !button;
  if (button) {
    $("deny").textContent = button.label;
    $("deny").onclick = button.go;
  }
  $("card").hidden = false;
}

function showLevels(levels) {
  for (const level of levels) {
    const label = document.createElement("label");
    label.className = "level";
    const radio = document.createElement("input");
    radio.type = "radio";
    radio.name = "access";
    radio.value = level.id;
    const name = document.createElement("span");
    name.textContent = level.name;
    const says = document.createElement("span");
    says.className = "small muted";
    says.textContent = level.says;
    label.append(radio, name, says);
    $("levels").append(label);
    radio.addEventListener("change", () => {
      $("warning").hidden = !level.warns;
      $("warning").lastElementChild.textContent = level.warns ?? "";
    });
  }
}

const picked = () => document.querySelector('input[name="access"]:checked')?.value;

function ask(query, asked) {
  const name = document.createElement("bdi");
  name.textContent = asked.name;
  $("title").replaceChildren("Let ", name, " use agentZ?");
  $("subtitle").textContent = "Sign in to say yes. This page keeps nothing.";
  $("app").textContent = asked.name;
  if (asked.on_computer) {
    $("goes-to").textContent = "An app on a computer";
    $("whose").textContent = "· not a website";
  } else {
    const host = document.createElement("b");
    host.textContent = asked.goes_to;
    $("goes-to").replaceChildren(host);
    const claude = asked.goes_to === "claude.ai" || asked.goes_to === "claude.com";
    $("whose").textContent = `· the ${claude ? "Claude " : ""}account that started this`;
  }
  $("over-ssh").hidden = !asked.on_computer;
  showLevels(asked.levels);

  const username = $("username");
  const password = $("password");
  const allow = $("allow");
  let busy = false;
  const update = () => {
    allow.disabled = busy || !picked() || !username.value.trim() || !password.value;
  };
  const fail = (message) => {
    $("error").textContent = message;
    $("error").hidden = !message;
  };
  // "input" also comes as a password manager fills the fields in.
  $("form").addEventListener("input", update);
  $("form").addEventListener("change", update);
  $("reveal").addEventListener("click", () => {
    const shown = password.type === "password";
    password.type = shown ? "text" : "password";
    $("reveal").setAttribute("aria-pressed", String(shown));
    password.focus();
  });
  $("deny").onclick = () => location.assign(asked.deny);
  $("form").addEventListener("submit", async (event) => {
    event.preventDefault();
    if (allow.disabled) return;
    busy = true;
    update();
    allow.textContent = "Allowing…";
    fail("");
    try {
      const name = username.value.trim();
      const wrong = "That username or password isn’t right.";
      const salt = await post("/api/auth/prelogin", { username: name });
      if (!salt.ok) throw new Error(salt.answer.error ?? wrong);
      const { client_salt, kdf_iterations } = salt.answer;
      const allowed = await post("/api/apps/approve", {
        query,
        access: picked(),
        username: name,
        auth_key: await authKey(password.value, client_salt, kdf_iterations),
      });
      if (!allowed.ok) throw new Error(allowed.answer.error ?? allowed.answer.refused ?? wrong);
      password.value = "";
      location.assign(allowed.answer.go);
    } catch (error) {
      fail(error instanceof TypeError ? "agentZ didn’t answer. Try again." : error.message);
      busy = false;
      allow.textContent = "Allow";
      update();
      password.select();
    }
  });

  username.value = kept("agentZ:account-session.json")?.username ?? "";
  $("asked").hidden = false;
  $("card").hidden = false;
  (username.value ? password : username).focus();
}

async function start() {
  applyTheme();
  const query = location.search.slice(1);
  const tryAgain = { label: "Try Again", go: () => location.reload() };
  try {
    const { ok, answer } = await post("/api/apps/request", { query });
    if (ok) return ask(query, answer);
    if (answer.back) {
      const go = () => location.assign(answer.back);
      return say(`${answer.app} can’t connect`, answer.says, { label: "Go Back to the App", go });
    }
    if (answer.refused) return say("This app can’t connect", answer.refused);
    say("This page isn’t ready", "agentZ lets no apps connect yet.");
  } catch {
    say("agentZ didn’t answer", "Check your connection, then try again.", tryAgain);
  }
}

// Back from the app, the browser may show this page as it was left, still at work.
addEventListener("pageshow", (event) => event.persisted && location.reload());
start();
