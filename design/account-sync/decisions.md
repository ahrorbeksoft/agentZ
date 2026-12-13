# Account sync and the HTTPS exit: design decisions

Picked on the design board (`design/account-sync/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Sync to machines, on a local account: B. A “Synced to” row on the card, with the picker as its dropdown

*Syncing an account*

**Today:** Each machine’s accounts are its own: Settings › Agents › Claude Agent shows the picked machine’s accounts, and an account is logged in on the machine it runs on. Its ⋯ menu has Rename…, Use for New Threads, Color, Refresh Usage, Open Usage Page, Show in Finder, Log Out and Remove Account…. With two or more accounts, the page lists them as lines and a line opens the full card in a dialog.

**B. A “Synced to” row on the card, with the picker as its dropdown** (from the card’s “When a limit is reached” row (Zed’s DropdownMenu)): A row on the card under the limits, beside “When a limit is reached”: “Synced to” with a button naming the machines (“proton” or “Not synced”). It drops down the same picker as A: a checkbox per machine and the route switch under each checked one. In the list of accounts, a synced account’s line carries a small “proton” tag. Antigravity’s card has no such row.

## 2. Claude’s long-lived login (setup-token): None of these

*Syncing an account*

**Today:** agentZ has two ways to show a login. A terminal login (Antigravity’s Google login, `agy acp --login`) runs in a small terminal under the login buttons, with a row under it to open the link it prints. A browser login shows “Continue in your browser” with Copy Link and “Open <host>”, a code in boxes when there is one, and Cancel.

**Note:** why not make it automatically and share it iwth other devices

## 3. A synced account’s card: C. B’s Synced row, and the same Network exit as every account

*On the other machine*

**Today:** An account’s card shows its avatar, name, tags (Default), the plan, when its usage was read, ⋯, its limits, and “When a limit is reached”. Every account on a machine was logged in on that machine.

**C. B’s Synced row, and the same Network exit as every account** (from B, with topic 4’s row): As B, but instead of a switch, the card has the Network exit row every account gets (topic 4), set to This Mac when you synced with the route switch on. One control for one setting, synced or not, and a synced account could exit through another machine too. The tags and Remove from proton… are B’s.

## 4. Network exit on any local account: A. A Network exit row on the card

*On the other machine*

**Today:** Every agent connects to its vendor straight from the machine it runs on. The card’s one setting row is “When a limit is reached”, a dropdown.

**A. A Network exit row on the card** (from the card’s “When a limit is reached” row (Zed’s DropdownMenu)): A row on every account’s card: “Network exit”, a dropdown with Direct (proton) and each of your machines whose Sharing has Agent HTTPS Exit on (others greyed, “Exit off”). Picking one adds the “via This Mac IP” tag. It applies to the agent, its login and its usage reads; the account’s threads restart on it.

## 5. Agent HTTPS Exit in Settings › Sharing: A. A switch under Network access, and the machines using it

*Sharing*

**Today:** Settings › Sharing, per machine (picker at the top): This network, Tailscale and Browsers switches with where each listens; Pair a Device; “Who can connect” (Trust my Tailscale account); and the devices let in, each with Revoke.

**A. A switch under Network access, and the machines using it** (from Sharing’s switches and its devices list with Revoke (t3code’s Sharing & access)): A fourth switch under Network access, “Agent HTTPS exit”, off by default. On, it says where it listens: the same addresses as This network and Tailscale (never every address), on its own port. With both of those off, it’s greyed (“Turn on This network or Tailscale first”). Under it, “Your machines using this Mac”: each machine with the accounts synced to it or going through this exit, and when it last did, with Revoke, which stops syncing those accounts there, deletes their login on that machine, and closes the exit to it.

## 6. Routing through a machine whose exit is off: B. It asks first

*Sharing*

**Today:** Nothing like it today. Confirmations agentZ asks for (Remove Account…, Use Reset) are small dialogs over the page.

**B. It asks first** (from agentZ’s confirmations (Remove Account…, Use Reset)): A small dialog: “Turn on Agent HTTPS exit on This Mac? Your machines’ agents can then reach Claude, Codex, Devin and Antigravity through this Mac, over Tailscale and this network. Only machines you pick can use it.” Cancel leaves the route off; Turn On does both.

## 7. Who renews Codex’s login on This Mac: A. Codex renews it, asked by agentZ

*How it behaves*

**Today:** agentZ never renews a login. Codex’s usage reader runs Codex’s own app-server and asks `account/read` without a refresh. Codex 0.173’s app-server also takes `account/read` with `refreshToken: true`, “requests a proactive token refresh before returning” (checked in its `generate-json-schema`; nothing was logged in or out).

**A. Codex renews it, asked by agentZ** (from Codex 0.173’s app-server (account/read with refreshToken), as agentZ’s usage reader runs it): When the access token nears its end (read from the token itself), or Codex nears its 8-day renewal, or proton asks, agentZ runs Codex’s app-server in that account’s folder and asks `account/read` with `refreshToken: true`. Codex renews and writes `auth.json` itself. agentZ sees the file change (as it does when a thread renews it) and sends proton the new copy, refresh token blanked.

## 8. How logins reach proton, app open or closed: A. Both: pushed while the app is open, pulled when it’s closed

*How it behaves*

**Today:** Machines talk only through the app: the app connects to each machine’s server (its socket, this network, Tailscale or SSH). Servers never connect to each other. This Mac’s server can listen on this network and Tailscale (Settings › Sharing).

**A. Both: pushed while the app is open, pulled when it’s closed** (from the spec): With the app open, it sends the new login to proton over the connection it already has, right away. With the app closed, proton’s server asks This Mac’s server for the latest over Tailscale or this network before starting a thread, when a Codex token nears its end, and when the vendor refuses the login.

## 9. Which hosts go through the exit: A. Fixed per agent

*How it behaves*

**Today:** There’s no exit today.

**A. Fixed per agent** (from the spec (the hosts it verified)): agentZ ships each agent’s list, the ones tested with these CLIs. Sharing shows them on hover over the exit’s line. A vendor’s new host comes with an agentZ update.

## 10. Claude’s telemetry host: direct or through the exit: B. Through the exit

*How it behaves*

**Today:** There’s no exit today.

**B. Through the exit** (from the spec’s optional host): That one Datadog host joins Claude’s list, so everything Claude Code sends leaves from This Mac.

## 11. When This Mac’s exit can’t be reached: A. Stop and say so

*How it behaves*

**Today:** There’s no exit today. A thread whose agent can’t reach its vendor fails its turn with the agent’s error.

**A. Stop and say so** (from agentZ’s failed turns (Try Again)): Its requests don’t go anywhere else. The turn fails with “This Mac’s exit isn’t reachable”, with Try Again, and the card says the same. To go on without it, set its Network exit to Direct yourself.
