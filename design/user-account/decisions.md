# agentZ accounts & cloud sync: design decisions

Picked on the design board (`design/user-account/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: settled.** All 9 topics are decided. `design-board handoff user-account` exports the picked mocks for building.

## 1. How machine tokens are stored in Cloudflare D1: A. End-to-end encrypted vault

*Account & Security*

**Today:** No cloud database exists. Each desktop app saves settings.json and machine-tokens.json on disk; each browser keeps its own list in localStorage.

**A. End-to-end encrypted vault** (from Bitwarden / 1Password / Syncthing): Your password derives two keys on the client: an auth hash for the Worker, and a vault key (PBKDF2/Argon2id + salt) that encrypts machines, routes, pinned cert fingerprints, device tokens, and settings with AES-256-GCM before uploading to D1. Sign in on any new browser or Mac and every machine connects immediately.

## 2. Login, password & who can sign up: B. Login + password, open sign-up

*Account & Security*

**Today:** No authentication on agent.1lc.uz — it only serves static files.

**B. Login + password, open sign-up** (from Standard web apps): Anyone visiting agent.1lc.uz can register with a username and password and get their own isolated rows in D1, rate-limited per IP by Cloudflare.

## 3. What a new browser sees at agent.1lc.uz: B. Welcome screen with Sign In & Add Machine

*Account & Security*

**Today:** A fresh browser at agent.1lc.uz shows the Welcome screen with “Add Machine…” (pairing link / address + code) and no account option.

**B. Welcome screen with Sign In & Add Machine** (from agentZ’s existing Welcome screen): Keeps agentZ’s familiar Welcome screen and adds “Sign in to sync machines & settings…” as the primary Get Started row right above “Add Machine…”. No login wall.

## 4. What your account stores and syncs: A. Machines, routes & tokens + B. Appearance & app preferences + D. Default agent behavior for new machines + C. Shared skills, instructions & MCP list

*What Syncs · pick any*

**Today:** Nothing syncs across devices. App preferences live in local settings.json / localStorage; machine connections live in settings.json + machine-tokens.json.

**A. Machines, routes & tokens** (from agentZ Machines + network pairing): Every saved machine (label, machine ID, Tailscale/LAN addresses, pinned cert fingerprint, SSH target for desktop, and device token when vault is enabled). Add a server once and every Mac and browser gets it.

**B. Appearance & app preferences** (from AppSettings (settings.json)): Theme mode, dark/light theme (JetBrains Dark), accent color, notification sounds, sidebar project grouping/order, thread panel layout, favorite models, and Usage/Stats filter defaults.

**D. Default agent behavior for new machines** (from Per-machine server settings): Stores your preferred default agent, model preferences, ACP v2, prompt suggestions, subthread limit, and auto-archive as account defaults (applied to newly connected machines without clobbering existing ones).

**C. Shared skills, instructions & MCP list** (from agentZ shared setup): Your global agent instructions, skills catalog metadata, and MCP server definitions (URLs/commands; OAuth secrets only if encrypted vault is picked).

**Comment on E:** remove that background pictures hit completely

## 5. How changes sync and merge across devices: B. Automatic sync + first-sign-in Merge / Replace

*What Syncs*

**Today:** No sync. Everything is local-only.

**B. Automatic sync + first-sign-in Merge / Replace** (from VS Code Settings Sync): Ongoing sync is automatic like A, but the very first time you sign in on a device that already has local machines or settings, a quick card asks: Merge with cloud (recommended), Replace local with cloud, or Push local to cloud.

## 6. Where Account lives in the app: D. Avatar menu in the title bar

*Where It Lives*

**Today:** Settings has four nav groups (agentZ, Threads, Agents, Machines). The sidebar footer has only the Settings gear icon.

**D. Avatar menu in the title bar** (from Zed’s GitHub avatar in title bar): A small avatar button in the top-right of the title bar opens a compact popover with sync status, Sync Now, Account Settings, and Sign Out.

## 7. Settings › Account page (signed in): A. Profile + Sync switches + Signed-in devices

*Where It Lives*

**Today:** Nothing yet.

**A. Profile + Sync switches + Signed-in devices** (from agentZ Settings (Sharing / Machines style)): Three native Settings sections: (1) Account card with username, Change Password, and Sign Out; (2) Cloud Sync with last synced time, Sync Now, and toggles for what syncs; (3) Signed-in Devices (This Mac, Chrome on macOS, Safari on iPhone) with Sign Out per session.

## 8. Sign In & Create Account UI: A. Modal dialog with Sign In / Create toggle

*Where It Lives*

**Today:** Nothing yet (Add Machine uses a centered modal dialog).

**A. Modal dialog with Sign In / Create toggle** (from agentZ Add Machine modal): Same centered modal used by Add Machine, with a segmented [Sign In | Create Account] toggle at the top, Username + Password fields, inline errors, and Enter to submit. Identical on desktop and web.

## 9. Cloudflare Worker & D1 setup: A. Same agentz-web Worker (/api/*) + one D1 DB

*Hosting & Operations*

**Today:** site/web/wrangler.jsonc deploys static files from target/web to agent.1lc.uz with no Worker code and no D1 database.

**A. Same agentz-web Worker (/api/*) + one D1 DB** (from Cloudflare Workers with Static Assets): Add main: "worker/index.ts" and one D1 binding (DB) to site/web/wrangler.jsonc. Static SPA assets keep serving at /, while /api/auth/* and /api/sync/* run on the exact same origin with HttpOnly cookies and zero CORS setup.
