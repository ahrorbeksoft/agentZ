# Devin's models and fusion: plan

The plan behind the `devin-fusion` design round. It covers choosing Devin's models, and above all its fusion pairings, in the who-answers picker, and how orchestrators choose them. It is written for the recommended options (1 C, 2 C, 3 C, 4 B, 5 B, 6 B, 7 A + B). Where another pick changes the work, the section says so. Build what `decisions.md` records once the user has picked; this file is the groundwork, not the spec.

## 1. What Devin reports

How this was measured: `devin acp` 3000.17.16, agentZ's registry install. The script sent `initialize` and `session/new` on each of agentZ's three Devin accounts (`accounts/devin/{4,5,6}`, their `XDG_DATA_HOME`), with `XDG_CONFIG_HOME` pointed at a scratch folder so nothing could reach a real config. It then sent `session/set_config_option` model switches on that empty session, and nothing else. No prompt was sent, nothing was logged in or out, and Devin's config is unchanged. The answer is in `session-new.json` and the model list in `devin-models.js`.

- **Protocol.** ACP v1. There is no `models` field (no `SessionModelState`); everything is in `configOptions`.
  - `agentCapabilities._meta` advertises `cognition.ai/sessionDefaultConfigOptions` among many other Cognition extensions.
  - The only `authMethods` entry is `devin-browser`.
- **Config options** (in this order):
  1. `mode`, category `mode`, 5 choices: Code, Smart, Ask, Plan, Bypass Permissions.
  2. `model`, category `model`, an ungrouped select of **185 values**. All three accounts get the same list. 67 are models and 118 are fusion pairings. Each choice carries `_meta["cognition.ai/supportsImages"]`; 10 of the 67 models are `false`.
  3. `thought_level`, category `thought_level`. Its choices depend on the model.
  4. `speed`, category `model_config`. Its choices depend on the model, and some models have none.
- **Efforts and Speed per model** (measured):

  | Model | Thinking | Speed |
  |---|---|---|
  | `swe-2-high` | medium, high, max | standard, ultrafast |
  | `swe-2-1-medium` | low … max | standard, ultrafast |
  | `swe-2-1-priority` | low … max | none |
  | `swe-2-medium-priority` | medium, high, max | none |
  | `claude-opus-5-5-medium` | low … max | standard, fast |
  | `gpt-6-3-astra-medium` | low … max | standard, fast |
  | `gemini-4-neon-high` | low … xhigh | none |
  | `glm-5-2` | none, high, max | none |
  | `kimi-k3-1-pro-max` | low, medium, high, max | none |
  | `gpt-5-4-none` | none … xhigh | standard, fast |
  | `adaptive` | none | none |
  | `claude-opus-4-6` and `claude-opus-4-6-thinking` | none | none |

- **A plain id names a family and the effort it starts on.**
  - `claude-opus-5-5-medium` means family `claude-opus-5-5`, starting at medium.
  - Picking `gpt-6-3-astra-high` sets Thinking to high, and `claude-fable-5-1-low` sets it to low.
  - Changing Thinking afterwards does not change the model's value: `swe-2-high` stays `swe-2-high` with Thinking on max.
  - Older ids have no suffix (`claude-opus-4-6`, `kimi-k2-6`, `swe-1-6`, `glm-5-2`).
  - Names repeat the effort for some models ("SWE-2.1 Medium", "SWE-2 High", "GPT-6.2 Sol High Thinking") and not for others ("Claude Opus 5.5").
- **Fusion ids.** The form is `fusion-<lead>-sidekick-<sidekick>`, named "Fusion (<lead name> + <sidekick name>)".
  - **11 leads**, each with the effort it starts on: claude-opus-5-5 medium, claude-fable-5-2 medium, claude-sonnet-5-5 high, gpt-6-3-astra high, gpt-6-2-astra high, gpt-6-2-sol high, gemini-4-neon high, claude-fable-5-1 low, gpt-5-6-sol low, claude-opus-5 low, gpt-6-1-sol low.
  - **11 sidekicks**, each a fixed model and effort: swe-2-medium, swe-2-1-medium, gpt-6-luna-high, gpt-6-1-terra-high, glm-5-2, gpt-5-6-sol-high, gpt-6-2-sol-high, swe-2-high, swe-2-flash-max, claude-sonnet-5-5-medium, claude-haiku-5-5-medium.
  - **121 − 3 = 118 pairings.** The 3 missing pairs are a model with itself: Sonnet 5.5 with Sonnet 5.5 Medium, GPT-6.2 Sol with GPT-6.2 Sol High, and GPT-5.6 Sol with GPT-5.6 Sol High.
  - With a pairing chosen, **Thinking offers the lead's efforts and starts at the lead's effort in the id**. The lead's Speed applies, and Claude Fable 5.1's lead has none. The sidekick's effort comes only from which sidekick is chosen.
  - The lead runs at Thinking's level. This is inferred from the above, not seen in a turn, since none was run.
- **Devin's CLI config is not ACP's.** `~/.config/devin/config.json` (the CLI's own home, not agentZ's accounts, whose config holds only `{"version": 1}`) has:
  - `agent.model: "swe-2-max"`
  - `agent.preferred_family_models`: `{swe-2: swe-2-max, gpt-5.6-sol: gpt-5-6-sol-medium, gpt-6-astra: gpt-6-astra-low, fusion: fusion-claude-opus-5-5-high-sidekick-swe-2-high, claude-fable-5-1: claude-fable-5-1-medium}`
  - These ids are family plus *current* effort. ACP refuses `fusion-claude-opus-5-5-high-sidekick-swe-2-high` (`-32602`, "Invalid value … for config option 'model'"). Its ACP equivalent is `fusion-claude-opus-5-5-medium-sidekick-swe-2-high` with Thinking on high.
- **What fusion is, in Devin's words** (its lead prompt, from the binary's strings): the lead plans, talks to the user, reviews and decides. The sidekick does the reading, editing, running and verifying. "The sidekick costs a small fraction of what your own turns cost."
- **Usage.** Devin's usage read (`GetUserStatus`, `accounts/devin.rs`) is per account. Nothing per model exists to show.

## 2. agentZ today (what changes)

- **Picker** (`crates/app/src/model_picker*`):
  - One row per value of the first `model`-category select, in the agent's order, minus hidden models.
  - Thinking comes from the first `thought_level` select, and Speed comes from `model_config`/`speed` selects.
  - No families. Nothing in agentZ special-cases Devin's models.
  - The list does not scroll to the current model when the picker opens.
- **Chip** (`agent_view/model_settings.rs::model_chip_label`): "{model name} · {effort}".
- **Defaults**: `AgentSettings.default_config_options` and `last_config_options` hold one model value and one effort, either shared or the account's own.
- **Agent control:**
  - `orchestrator_capabilities` (`server/tools/threads.rs`, `advertised_models`/`advertised_efforts` in `server/tools.rs`) lists every shown `{id, name}`, plus the current model's efforts. It repeats both per account.
  - `delegate_task` (`server/tools/launch.rs::launch_spec`) matches `model` and `effort` exactly, by id or name. It checks effort against the options from before the switch. `agent_thread/src/choices.rs` drops an effort the new model doesn't offer, silently.

## 3. Data model: Devin's model grammar

The parsing goes in a new module, `agentz_protocol/src/models/devin.rs`. `models.rs` gains `pub mod devin;` and stays under 300 lines. Only Devin uses it, chosen by the agent's description, so every other agent is unchanged.

```rust
/// How an agent's model values read, from its description.
pub enum ModelGrammar { Plain, Devin }

/// A Devin model value, read.
pub enum DevinModel<'a> {
    /// `claude-opus-5-5-medium`: the family, and the effort it starts on.
    Plain { family: &'a str, starts_at: Option<&'a str> },
    /// `fusion-<lead>-sidekick-<sidekick>`.
    Fusion { lead: &'a str, lead_starts_at: Option<&'a str>, sidekick: &'a str },
}

pub fn parse(value: &str) -> DevinModel<'_>;
/// A name without the effort the value ends in ("SWE-2.1 Medium" → "SWE-2.1"), else the name.
pub fn display_name(value: &str, name: &str) -> SharedString;

/// The fusion pairings in a model select: leads (family, name, first value), sidekicks
/// (value, name), and which pairs exist, all in Devin's order.
pub struct Fusion { pub leads: Vec<Lead>, pub sidekicks: Vec<Sidekick>, pairs: BTreeSet<(usize, usize)> }
impl Fusion {
    pub fn from_choices(choices: &[(String, String)]) -> Option<Fusion>; // None: no pairings
    pub fn value(&self, lead: &str, sidekick: &str) -> Option<&str>;   // the ACP value
    pub fn sidekicks_for(&self, lead: &str) -> impl Iterator<Item = &Sidekick>;
}
```

- **Effort words** are `none|low|medium|high|xhigh|max`.
  - `display_name` strips the trailing effort word only when the value ends in that same effort. "GLM-5.2 High" (`glm-5-2`) keeps its name.
  - It also strips " Thinking" after an effort word, and keeps " Priority".
- **Parsing failure** falls back to `Plain` with no `starts_at`, so a Devin release with new ids shows them as plain rows.
- **The description field.** `AgentDescription` (`accounts/descriptions.rs`) gets `model_grammar: ModelGrammar`. It is `Devin` in `accounts/devin.rs` and `Plain` elsewhere.
  - The app learns it with the agent's listing, from the field `AccountsListing` already sends descriptions in.
  - Custom agents get `Plain`. The mock agent's description in tests can set `Devin`.
- **Remembered sidekicks** (3 C):
  - New field `AgentSettings.fusion_sidekicks: BTreeMap<String, String>`, lead family to sidekick value, `#[serde(default)]`.
  - It is written per account (or Shared when the account follows Shared's defaults) whenever a thread's model becomes a fusion value. The server already learns options in `server/thread_changes.rs`; hook it there.
- **Default pairing** (3 B/C): stored as the Devin value itself in `default_config_options["model"]`, as today, *or* in a new `default_fusion: Option<String>` (a fusion value) when the default model is not a pairing.
  - Prefer the second. It lets "default model Claude Opus 5.5" and "default pairing Opus + SWE-2 High" coexist.
  - Settings › Agents › Devin › Defaults gets the "Fusion pairing" row with Lead and Sidekick menus.
- **No migrations** (AGENTS.md). Both new fields take `#[serde(default)]`.

## 4. Picker (1 C, 2 C, 6 B, 7 A + B)

The work is in `crates/app/src/model_picker/data.rs`, which builds `TargetData`. `render.rs` and `render/controls.rs` draw it. New code goes in `model_picker/devin.rs` (the grammar-aware folding), so `data.rs` stays under 600 lines.

- **Rows** (`PickerModel`). For a target whose agent has `ModelGrammar::Devin`:
  - **Plain values** become rows with `display_name`, grouped into 22 px headings (`PickerModel.group`, the same field ACP-grouped selects use).
    - The group is the name's first word ("SWE", "Claude", "GPT", "Gemini"). "Adaptive" goes with SWE. Makers with fewer than 3 models go to "Other".
    - Groups appear in Devin's order of first appearance.
    - Plain values that come after the last fusion value in Devin's order go under "Older models".
  - **Fusion values** fold into a "Fusion" group, placed after the current models and before "Older models". It has one row per lead, keyed by the lead family (`fusion:<family>`), named by the lead's display name.
    - The row's muted suffix is "+ {sidekick name}". The sidekick is the target's remembered sidekick for that lead, else the default pairing's when its lead matches, else the lead's first pairing in Devin's order.
    - A lead row is current when the current value is a pairing with that lead.
    - **Picking a lead row** sends the pairing's ACP value (`Fusion::value(lead, sidekick)`) through the existing `choose_model`. The effort stays as `choose_model` keeps it today, and Devin moves Thinking to the lead's starting effort.
  - **Hidden models** keep working on real values:
    - A lead row is hidden when *every* pairing of that lead is hidden.
    - The Models tab (Settings) lists the lead rows with one switch each, which hides or shows all of that lead's pairings.
    - Your current hidden list (117 pairings) then hides every lead except the ones with a pairing still shown.
  - **Favorites** store the real ACP value (a pairing). A favorite row shows as "Claude Opus 5.5 + SWE-2 High".
  - **Search** matches the display name, the group, and for lead rows "fusion" plus the lead's name. "opus" finds the Opus lead row and the plain Opus models.
- **Right column** (`controls.rs`). For a current fusion value, a **Sidekick** heading and row go above Mode, drawn like Speed's (round 7 1 D).
  - A new `FlyoutKey::Sidekick` lists the target's sidekicks in Devin's order, at round 7's 216 px. Sidekicks without a pairing for this lead are dimmed and not clickable.
  - A pick sends `Fusion::value(lead, sidekick)` as a model change, keeping Thinking.
  - The column already scrolls (`options_scroll`). With 5 efforts, Speed sits below the fold, which is the cost named on the board.
- **Thinking** is unchanged: it is Devin's `thought_level` for the current value, which for a pairing is the lead's.
- **Open on the current model** (7 A): in `ModelPicker::new` and `select_tab`, call `models_scroll.scroll_to_item(current row index)` once the rows are laid out. Today it sets `selected_index` but never scrolls.
- **No-image mark** (7 B):
  - `PickerModel.takes_images: Option<bool>` comes from the choice's `_meta["cognition.ai/supportsImages"]` (any agent that sends it). Rows with `Some(false)` draw a muted 11 px icon with the tooltip "Takes no images".
  - The composer shows a notice when an image is attached while such a model is chosen (`agent_view/composer_images.rs`).
- **Chip** (6 B):
  - `model_chip_label` takes the target's grammar. For a fusion value, `model_name` is the lead's display name and `rest` is " + {sidekick} · {effort}". `rest` is muted and truncated first, as `rest` is today.
  - For a plain Devin value, `model_name` is `display_name`.
- **Sizes**: card 496 × 316, rows 28 px, headings 22 px, flyout 216 px, all as built. Every size stays in rems.

## 5. Agent control (4 B, 5 B)

The work is in `server/tools.rs` (`advertised_models`, `advertised_efforts`), `server/tools/threads.rs`, `server/tools/definitions.rs` and `server/tools/launch.rs`. The new code goes in `server/tools/fusion.rs`.

- **Capabilities for a Devin entry:**
  - `models`: the shown plain values as `{id, name}`, with names from `display_name`. Fusion values are left out.
  - `efforts` is still the current model's list. `effortsDependOnModel: true` marks agents whose `thought_level` choices changed with the model at least once; the server sees this when options arrive.
  - `fusion`: `{about, leads: [{id: family, name}], sidekicks: [{id: value, name}], unpaired: [[lead, sidekick]], default: {lead, sidekick}}`. Only shown leads and sidekicks are listed, by the hidden rule above. `about` is the one sentence on the board (5 B).
  - **Accounts.** An account whose models, efforts and modes equal the agent's says `sameAsAgent: true` in place of repeating them. This is generic, for every agent.
  - **Size.** Devin's entry for 3 accounts goes from 72.6 KB (≈18.6k tokens) with nothing hidden to about 5.5 KB (≈1.4k). These are computed on the board from the real list.
- **`delegate_task` / `delegate_tasks` / `agentz_thread_launch`.**
  - New optional parameter `sidekick`, a sidekick id or name: "A Devin fusion sidekick from orchestrator_capabilities' fusion.sidekicks, with model as its lead (or model "fusion" for the default pairing). Only when the user asks for fusion or names a pairing."
  - `model` also takes a lead (by family id or name) when `sidekick` is given, and the word `fusion`.
  - **Resolution**, in `launch_spec`:
    1. `model == "fusion"` and no sidekick: the default pairing.
    2. A lead and a sidekick: `Fusion::value`.
    3. A lead without a sidekick: its remembered sidekick, else the default's.
    4. Anything else: today's exact match on value or name, so full fusion ids still work.
  - **Errors** (`model_unavailable`):
    - "Devin has no pairing of {lead} with {sidekick}. Its sidekicks for {lead}: …"
    - "Devin has no fusion lead {x}. Its leads: …"
    - "Devin has no default fusion pairing. Name a lead and a sidekick."
    - The unknown-model error lists names (display names, pairings as lead rows) instead of 185 ids.
- **Effort checked after the switch** (a fix every agent gets):
  - Today `launch_spec` checks `effort` against the options from before the switch, and `agent_thread/src/choices.rs::applies` drops it silently.
  - Instead, `launch_spec` checks against the *known efforts of the target model* when agentZ has seen them. The new `AgentSettings.model_efforts: BTreeMap<String, Vec<String>>` is learned in `thread_changes.rs` whenever options arrive with a model and a `thought_level`.
  - When the efforts aren't known yet, the effort is sent, and `start_launched` reports a dropped effort to the parent as `effort_unavailable` with the efforts the model offers.
- **Instructions:** unchanged under 5 B. `orchestration_instructions.rs` keeps "Never switch unasked". The user's own rule (subthreads run Claude Opus unless told otherwise) is theirs and is not encoded anywhere. 5 C would add its one line to `prompt_instructions`.

## 6. Mock agent and tests (never a prompt to a real agent)

- **`mock_agent.py` gains `MOCK_MODELS_FILE`**: a JSON file holding an ACP `model` select's `options` (or `{options, efforts, speeds}`).
  - With it, `config_options()` offers those values in place of opus/sonnet/haiku.
  - It also offers per-model Thinking and Speed: `efforts`, a map from value prefix to efforts, defaulting to the id's grammar with low…max; and `speeds`, a map from value prefix to speeds or none.
  - `set_config_option` for `model` then sets `thought_level` to the effort the value ends in, as Devin does.
  - A test can point it at a trimmed copy of `design/devin-fusion/session-new.json`'s model option. Keep a 12-value fixture in `crates/agent_thread/test_support/devin_models.json`: 4 plain models, 2 leads × 3 sidekicks with one unpaired, and 2 older models.
  - Document it in the mock's docstring and in AGENTS.md's mock list.
- **Protocol** (`agentz_protocol/src/models/devin/tests.rs`):
  - `parse` and `display_name` over every value in the real list, checked by loading `session-new.json` from `design/` through `include_str!`, or a copy in `test_support`.
  - `Fusion::from_choices` gives 11 leads, 11 sidekicks and 118 pairs, with the 3 unpaired pairs.
  - The fallback on an unknown form.
- **Server** (`agentz_server/src/tests/`, mock agent with `MOCK_MODELS_FILE`, description with `ModelGrammar::Devin`):
  - capabilities list leads and sidekicks, leave fusion values out of `models`, and say `sameAsAgent`
  - `delegate_task` with model plus sidekick starts the right value, and the mock's `settings` prompt names it
  - `model: "fusion"` uses the default, then the remembered sidekick
  - an unpaired pair gives the error that names the lead's sidekicks
  - an effort that the target model lacks fails before starting, when known
  - `effort_unavailable` when it was dropped after the switch
  - a full fusion id still works
- **App** (`agent_view/tests/models.rs`, the existing helpers with `model_options` fed the fixture):
  - the Fusion heading shows lead rows with their suffix, and picking one sends the pairing's value
  - the Sidekick row and flyout appear only for a pairing, dim unpaired sidekicks, and send the value
  - lead rows hide when all their pairings are hidden
  - group headings and "Older models"
  - `display_name` in rows and the chip
  - the picker opens scrolled to the current row (debug bounds inside the list's bounds)
  - the no-image icon
- **Docs:** `docs/architecture.md`'s Model picker and Agent control sections get the grammar, the fusion rows, Sidekick, and the capabilities shape.

## 7. Order of work

1. `models/devin.rs` with its tests, and the mock's `MOCK_MODELS_FILE` with its fixture.
2. Agent control: `fusion` in capabilities, `sidekick` in delegation, `sameAsAgent`, efforts checked after the switch. This needs no UI and helps orchestrators first.
3. Picker: display names and groups (2), fusion lead rows and the Sidekick setting (1), remembered sidekicks and the default pairing (3).
4. Chip (6), open on the current model and the no-image mark (7).
5. Docs and screenshots.

## 8. Open questions for the user

- Should a lead row's suffix show when the row isn't current? It shows the sidekick the row would pick, which is honest but adds text to 11 rows.
- Should "Older models" (Devin's tail, after fusion) be collapsed by default?
- Should `fusion.about` quote Devin's own wording, or agentZ's sentence on the board?
