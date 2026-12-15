# Thread view capture review (design/mobile-view, topics 6–11, 16)

`before/` has the phone (390×660) and desktop captures of the thread view before the
redesign, `after/` the same scenarios with it built — all dark, all driven through the
web rig of `tools/README.md`. `*.compare.png` puts mock, before and after side by side
(the new sheets have no before panel; the 16-* chrome shots have no mock panel, except
16-home which compares against `home-screen-A`).

## Scenarios

| scenario | mock | before | after | compare |
| --- | --- | --- | --- | --- |
| conversation | handoff/conversation-A.png | before/06-conversation.png | after/06-conversation.png | 06-conversation.compare.png |
| tool calls expanded | handoff/conversation-A.png | before/06-tool-call.png | after/06-tool-call.png | 06-tool-call.compare.png |
| diff open | handoff/diffs-A.png | before/07-diff.png | after/07-diff.png | 07-diff.compare.png |
| diff scrolled sideways | handoff/diffs-A.png | — | after/07-diff-scrolled.png | 07-diff-scrolled.compare.png |
| composer at rest | handoff/composer-A.png | before/08-composer-rest.png | after/08-composer-rest.png | 08-composer-rest.compare.png |
| composer focused | handoff/composer-A.png | before/08-composer-focused.png | after/08-composer-focused.png | 08-composer-focused.compare.png |
| thread settings sheet | handoff/pickers-A.png | before/09-picker-model.png | after/09-picker-model.png | 09-picker-model.compare.png |
| thread settings scrolled | handoff/pickers-A.png | — | after/09-picker-model-scrolled.png | 09-picker-model-scrolled.compare.png |
| add sheet | handoff/pickers-A.png | before/09-picker-add.png | after/09-picker-add.png | 09-picker-add.compare.png |
| approval docked | handoff/approvals-A.png | before/10-approval.png | after/10-approval.png | 10-approval.compare.png |
| question docked | handoff/questions-A.png | before/11-question.png | after/11-question.png | 11-question.compare.png |
| questions docked | handoff/questions-A.png | before/11-questions.png | after/11-questions.png | 11-questions.compare.png |
| plan docked | handoff/questions-A.png | before/11-plan.png | after/11-plan.png | 11-plan.compare.png |
| attention banner | handoff/questions-A.png | before/11-banner.png | after/11-banner.png | 11-banner.compare.png |
| reply footer | — | before/16-message-actions.png | after/16-message-actions.png | 16-message-actions.compare.png |
| message sheet | — | — | after/16-message-sheet.png | 16-message-sheet.compare.png |
| user message sheet | — | — | after/16-user-message-sheet.png | 16-user-message-sheet.compare.png |
| thread menu sheet | — | — | after/16-thread-menu.png | 16-thread-menu.compare.png |
| review changes open | — | — | after/16-review-changes.png | 16-review-changes.compare.png |
| after Review Changes + Back | — | before/16-after-tap-header.png | after/16-after-tap-header.png | 16-after-tap-header.compare.png |
| thread list | handoff/home-screen-A.png | before/16-home.png | after/16-home.png | 16-home.compare.png |
| desktop conversation | — | before/desktop-conversation.png | after/desktop-conversation.png | — |
| desktop tool call | — | before/desktop-tool-call.png | after/desktop-tool-call.png | — |
| desktop diff | — | before/desktop-diff.png | after/desktop-diff.png | — |
| desktop composer focused | — | before/desktop-composer-focused.png | after/desktop-composer-focused.png | — |
| desktop picker | — | before/desktop-picker-model.png | after/desktop-picker-model.png | — |
| desktop approval | — | before/desktop-approval.png | after/desktop-approval.png | — |
| desktop question | — | before/desktop-question.png | after/desktop-question.png | — |
| desktop plan | — | before/desktop-plan.png | after/desktop-plan.png | — |
| desktop at 1024 | — | before/desktop-1024-conversation.png | after/desktop-1024-conversation.png | — |

Re-running: `tools/README.md` — the rig lives on the build box; one command captures a
profile into an output directory, `tools/compare.py` rebuilds the panels from `before/`
and `after/` on the Mac.
