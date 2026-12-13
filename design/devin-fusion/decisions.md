# Devin Models & Fusion: design decisions

Picked on the design board (`design/devin-fusion/`, see `design/README.md`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

## 1. How fusion shows in the picker: Not decided yet

*Model list*

**Today:** Devin's `model` option lists 185 ids: 67 models and 118 fusion pairings, each a row named as Devin names it, "Fusion (Claude Opus 5.5 Medium + SWE-2 High)". They are 11 leads × 11 sidekicks less 3 pairs Devin doesn't make, in rows 52–169 of Devin's order, so the list is 185 rows (5,365 px) in the 280 px column, and a fusion name is cut off at "Fusion (Claude Opus 5.5 Medi…". You have hidden 180 models in Settings › Models (117 of them pairings), leaving 5. Pictures: where the pairings start, a search for "fusion opus 5.5", and the picker opened with a pairing chosen. The lead's effort in the id ("Medium") is only the Thinking level it starts on: Devin's Thinking row sets the lead's effort (low to max), and the sidekick's effort is part of the sidekick's choice ("SWE-2 Medium" and "SWE-2 High" are two sidekicks).

## 2. Devin's other models: names, groups and variants: Not decided yet

*Model list*

**Today:** The 67 other models show in Devin's order with Devin's names. Names mix the effort in for some ("SWE-2.1 Medium", "SWE-2 High", "SWE-2 Medium Priority", "GLM-5.2 High") and not others ("Claude Opus 5.5" is `claude-opus-5-5-medium`). As with fusion, the effort in an id is only the Thinking level it starts on: Devin keeps `swe-2-high` when Thinking is set to Max. A few are true variants: SWE-2, SWE-2.1 and SWE-2 Flash each have a "Priority" twin (no Speed row, other efforts), Claude Opus and Sonnet 4.6 come in plain, Thinking, 1M and Thinking 1M, and GLM-5.2 in plain and 1M. The last 16 rows, after the fusion block, are older models. Devin's efforts differ per model: SWE-2 offers Medium–Max, SWE-2.1 Low–Max, GLM-5.2 None/High/Max, Gemini 4 Neon Low–XHigh, Claude Opus 4.6 none.

## 3. Default fusion pairing: Not decided yet

*Defaults*

**Today:** Settings › Agents › Devin › Defaults keeps one model value and one Thinking level, shared by the accounts unless one keeps its own: today `claude-opus-5-5-medium` at High. A pairing is just one of the 185 values in its Model menu. Devin's own CLI keeps a preferred variant per family in `~/.config/devin/config.json` (`agent.preferred_family_models`: swe-2 → swe-2-max, gpt-5.6-sol → gpt-5-6-sol-medium, gpt-6-astra → gpt-6-astra-low, fusion → fusion-claude-opus-5-5-high-sidekick-swe-2-high, claude-fable-5-1 → claude-fable-5-1-medium). That's the CLI's own home; agentZ's Devin accounts have their own config, which holds only `{"version": 1}`. Those ids are the CLI's, effort included: ACP refuses `fusion-claude-opus-5-5-high-sidekick-swe-2-high` ("Invalid value … for config option 'model'"); its ACP form is `…-medium-sidekick-swe-2-high` with Thinking on High.

## 4. What orchestrators see and pass: Not decided yet

*Agent control*

**Today:** `orchestrator_capabilities` lists each agent's shown models as `{id, name}` (hidden ones left out), its efforts and modes, and for an agent with several accounts the same again per account. With nothing hidden, Devin's entry is the 185 ids four times over: 72.6 KB ≈ 18,593 tokens; with your hidden list it is 5 models. `efforts` are the current model's only (SWE-2's Medium/High/Max, though Claude Opus 5.5 in Devin offers Low–Max). `delegate_task` takes `model` (an id or name, exact, hidden ones accepted) and `effort`, checked against the efforts known before the switch; an effort the new model lacks is then dropped silently. An unknown model answers with every id: 7.5 KB. agentZ's orchestrator instructions say only "Choose with agentId, account, model and effort … Never switch unasked."

## 5. When an orchestrator picks fusion or a Devin model: Not decided yet

*Agent control*

**Today:** Nothing tells an orchestrator what fusion is or when to use it. The orchestration instructions (above, in every thread's first prompt) say to choose with `model` and `effort` and never to switch unasked; a task without a model runs on the parent's model for the same agent, or the agent's default. Your rule that subthreads run Claude Opus unless you say otherwise is your own instruction to your agents; agentZ's defaults don't change in any option. Devin's own lead prompt describes fusion: the lead plans, reviews and talks to the user; "the sidekick costs a small fraction of what your own turns cost", and does the reading, editing, running and verifying.

## 6. The chip with a fusion pairing: Not decided yet

*Composer*

**Today:** The who-answers chip reads "{model name} · {effort}", truncated at the end only when the footer is too narrow. With a fusion pairing it reads "Fusion (Claude Opus 5.5 Medium + SWE-2 High) · High": about 350 px, the whole footer's left half in a 560 px window (picture), and in a narrower composer (a split pane) it ends in "…" before the sidekick. "Medium" is the lead's starting effort; it runs at "High".

## 7. Smaller things found along the way: Not decided yet

*Also found · pick any*

**Today:** Devin marks each model with `_meta["cognition.ai/supportsImages"]` (10 of its 67 models take no images: SWE-2 Flash and its Priority twin, GLM-5.3, GLM-5.2 and its 1M, Ergo 1.0, Nemotron 3.5 Lightning, Nemotron 3 Ultra, DeepSeek V4 Flash and V4 Pro), which agentZ ignores. The picker opens at the top of the list even when the current model is a pairing 130 rows down. Devin's usage read (GetUserStatus) is per account, not per model, so there is nothing per model to show.
