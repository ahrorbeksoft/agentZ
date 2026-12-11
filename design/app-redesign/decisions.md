# App Redesign (Foundation): design decisions

Picked on the design board (`design/app-redesign/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. Overall aesthetic & visual direction: A. Neutral Dark (Codex / t3code calm)

*Design System*

**Today:** agentZ currently uses Zed’s IDE theme tokens and chrome: stacked title bar + sidebar + pane headers, 10–12 px labels in dim placeholder grey, and flat 1 px opaque borders across every box and sheet.

**A. Neutral Dark (Codex / t3code calm)** (from Codex app + t3code): Clean neutral dark surfaces (`#131417` sidebar, `#191b1f` canvas, `#21242a` cards, `#272b33` composer), ultra-subtle `rgba(255,255,255,.08)` hairlines, crisp `#f1f3f7` text with high-contrast `#b6bcc8` secondary copy, 14–15 px scale, and one restrained blue accent.

## 2. Theme system: drop Zed themes or normalize them?: B. Curated 6 surfaces + Accent color picker

*Design System*

**Today:** agentZ bundles 16+ Zed theme JSON files (One, JetBrains, JetBrains Islands, Claude, t3code palettes). Because Zed’s schema has 60+ IDE tokens (`panel_background`, `editor_background`, `element_background`, `text.placeholder`, `border`), most Zed themes produce ugly borders, flat surfaces, or unreadable dim text in an agent app.

**B. Curated 6 surfaces + Accent color picker** (from macOS / Linear / Arc): Same 6 hand-tuned Dark & Light surface themes as A, PLUS an independent Accent picker (Blue, Terracotta, Emerald, Violet, Monochrome). You get full personalization while surface contrast, hairlines, and text legibility stay rock-solid.

## 3. App-wide typography scale & density: A. Comfortable Modern (14 px UI · 15 px prose · 12.5 px meta)

*Design System*

**Today:** Most UI text in agentZ uses Zed’s `LabelSize::Small` (12 px) and `LabelSize::XSmall` (10–11 px) in dim placeholder grey, with 5 px bars and 20 px KPI values. Even with ⌘+, the ratio between tiny 10 px chrome and 14 px prose stays awkward.

**A. Comfortable Modern (14 px UI · 15 px prose · 12.5 px meta)** (from Codex app / t3code): Sets a hard floor of 12.5 px (never 10–11 px). Sidebar rows & controls at 14 px, thread messages at 15 px (`1.6` line-height), hero stats at 30–34 px, bars at 10 px, and 44–48 px row height.

## 4. Window chrome & top-level navigation: A. Full-height sidebar (Codex / Claude style) + single pane header

*Navigation & Layout*

**Today:** A full-width 40 px title bar holds Agents | Workspaces tabs, Project switcher, Artifacts, Waiting badge, and Machines; below it sits the sidebar (with tiny 28 px footer icon buttons for Settings, Usage, Stats) and a separate thread header bar.

**A. Full-height sidebar (Codex / Claude style) + single pane header** (from Codex app / Claude Desktop): Eliminates the full-width top title bar! The sidebar runs full-height with traffic lights + sidebar toggle + New Thread at the top, Projects & Threads in the middle, and clear labeled items (`Workspaces`, `Usage & Stats`, `Settings`) at the bottom. The main pane gets ONE calm 50 px header.

## 5. Thread reading & composer feel: A. Calm centered stream + quiet inline tools + floating composer

*Thread & Composer*

**Today:** Thread messages sit in a centered column with right-aligned user bubbles and Zed-style bordered tool cards; the composer is a raised card with small 12 px pickers.

**A. Calm centered stream + quiet inline tools + floating composer** (from Claude Desktop / Codex app): 740 px reading column, soft right-aligned user bubble, borderless assistant prose at 15 px (`1.62` line-height), quiet single-line tool pills that expand on click, and a generous 16 px-radius floating composer.

## 6. How Usage, Stats & Settings open: B. Focused centered modal sheet (max 1,020 px) + Limits | Stats tabs

*Navigation & Layout*

**Today:** Usage, Stats, and Settings each open as separate full-window overlay sheets (24 px from every window edge) with no max-width inside, covering the sidebar and stretching 12 px content across 1,400 px.

**B. Focused centered modal sheet (max 1,020 px) + Limits | Stats tabs** (from t3code AppRouteModal, sized cleanly): Keeps the floating overlay sheet (Escape returns straight to your open thread), but caps the sheet itself at a crisp 1,020 px centered window over a dimmed backdrop instead of stretching to 1,400 px, combining Limits and Stats as tabs.
