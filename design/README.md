# Design boards

Before changing agentZ's UI, the user picks from designs on a local board: every part of the
change as a topic with a few mocked options, a comment box on each, and a note per topic. Their
picks are saved here and become the spec. Nothing is published anywhere.

The board is the fleet project's `design-board` tool (`~/.local/bin/design-board`, its skill in
`~/projects/fleet/agents/skills/design-board/SKILL.md`), whose engine is vendored in `board/`
(`app.js`, `board.css`, `decisions.js`, `theme.js`, beside agentZ's own `mock.js` and
`mock.css`). A project's `board/` files override the tool's engine.

```sh
design-board serve --detach --port 4491   # http://127.0.0.1:4491 lists every round
```

4477 is often another project's board: check `design-board status` before linking. Give the
user the round's link (`http://127.0.0.1:4491/<round>/`). Don't open it yourself: that would
steal focus. Every mock is a live page: a click opens it full size, where its rows open and
close, 1–9 flip between options and Space shows today's look.

## Reading a round's decisions

Each round is a folder (`workspaces/`, …). As the user picks and comments, the server writes:

- `decisions.md`: the spec. For each topic, what it does today, the option(s) picked with their
  description and source, and the user's comments and notes. Build from this.
- `choices.json`: the raw picks, which the board loads back.

Comments refine a pick ("A, but hide it like herdr does"); read them as part of the spec. After
editing a round's topics, run `design-board decisions <round>` to rewrite `decisions.md`. Don't
regenerate an older round's: some carry notes written by hand ("Changed after it was built").

## Making a new round

1. `design-board new <round> --title "…"`, and screenshot what's there now (see Testing in
   `AGENTS.md`) into `<round>/img/`, or give a topic a `nowUrl` that draws today's look live.
2. **Components first.** Topics with `component: true` come first: each option gives `ui`
   helpers (a row, a card, a file view, …) and its `css`. Every later mock is called as
   `mock(ui)` with the picked (or recommended) helpers, so a pick there redraws every screen
   after it.
3. Write the topics, one `TOPICS.push({...})` each:

   ```js
   TOPICS.push({
     id: 'rows', section: 'Sidebar', title: 'Workspace rows',
     size: 'narrow',          // card width: narrow (≈300px mocks), medium, wide
     type: 'multi',           // only for "pick any" feature lists; omit for "pick one"
     rec: 'A',                // your recommendation(s)
     now: 'What it does today…', nowImg: 'img/now-rows.png', issues: ['…'],
     options: [
       { key: 'A', name: 'Tidied two lines', from: 'herdr rows', desc: '…', good: '…', cost: '…',
         mock: (ui) => frame(sidebar({ list: currentList() }), { w: 290, h: 470 }) },
       // … usually three to five
     ],
   });
   ```

   Say where each option comes from (Zed, t3code, herdr, cow) or mark it `new`.
4. Mocks are HTML strings built from `board/mock.js` (One Dark tokens at the app's sizes) and
   styled by `board/mock.css` and the round's own stylesheet. Mocks keep their real size and
   are zoomed to fit their card.
5. Draw from the user's real data where it helps them decide (`tool-calls-4/make_data.py`
   reads their sessions into a `data.js`). That data stays local: gitignore it, since this
   repository is public, and replace addresses and secrets as it's made.
6. `design-board check <round>` renders every mock; `design-board shots <round>` screenshots
   each topic for you to look at.
