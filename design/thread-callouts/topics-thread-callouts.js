// Thread callouts: the error banner over the composer and the MCP sign-in card, alone and
// together. Every scene is the same Antigravity thread whose turn failed.

// 1. The error banner's look and placement --------------------------------------------------
TOPICS.push({
  id: 'banner', section: 'Error banner', title: 'Its look and where it sits', size: 'wide', rec: 'B',
  now: 'render_errors draws ui’s Callout (Error: ⓧ, a 12 px title, the error in muted 12 px, copy and × at the top right) in a div with 8 px sides and 8 px under it, so it spans the whole thread, 8 px from its edges, with a rule along its top and a red tint at 8%. The composer under it is a card 16 px in from the sides and at most 736 px wide, centered. In a pane wider than 768 px the banner runs far past the composer on both sides. Pictures here are recreated from the code in HTML, not captured.',
  nowImg: 'img/now-thread-foot.png',
  issues: [
    'The banner is full width and square while the composer is a centered, rounded card: the two don’t line up, so the error reads as a strip of the window, not of the composer it sits on.',
    'The tint runs edge to edge, so a one-line error paints a red band across the whole pane.',
  ],
  options: [
    {
      key: 'A', name: 'Flush on the composer, as Zed', from: 'Zed: thread_view.rs render_thread_error',
      desc: 'Zed puts the thread error’s Callout straight above the message editor, edge to edge, with only a rule along its top (CalloutBorderPosition::Top) and no gap around it. Here: drop the 8 px inset, so the callout runs the full width as Zed’s panel does, buttons as topic 2 picks.',
      good: 'Exactly Zed’s callout and placement; one rule, no box.',
      cost: 'Zed’s editor is full width too; agentZ’s composer is a centered card, so the full-width strip still doesn’t line up with it in a wide pane.',
      mock: () => tcScene({ above: tcAboveFlush(tcErrorZed()) }),
    },
    {
      key: 'B', name: 'A card at the composer’s width', from: 't3code: Alert’s shape (alert.tsx); Zed: Callout’s content',
      desc: 'The same callout, as a card: the composer’s width and sides (16 px, at most 736 px), 10 px corners, a 1 px border in the theme’s error.border, the 8% tint inside it only, 8 px above the composer. t3code’s Alert has this shape (rounded, border error/32, error surface); the content stays Zed’s.',
      good: 'Lines up with the composer, so it reads as part of it. The tint covers only the card.',
      cost: 'One more rounded box in the thread’s foot; the limit and login notices above the composer would follow it to match.',
      mock: () => tcScene({ above: tcAboveDocked(tcErrorCard()) }),
    },
    {
      key: 'C', name: 'Joined to the composer’s top', from: 'new',
      desc: 'The error becomes the composer card’s top section: inside its outline and 16 px corners, the tinted callout, a rule, then the input. × removes the section and the composer is plain again.',
      good: 'Can’t look detached: it is the composer.',
      cost: 'Neither Zed nor t3code does it. A long error (Show full error) pushes the input down inside the card.',
      mock: () => tcScene({ above: '', composer: tcComposer(`<div style="margin:0 -8px 8px;border-bottom:1px solid var(--b)">${tcErrorZed({ style: '' })}</div>`) }),
    },
    {
      key: 'D', name: 'Floating at the conversation’s top', from: 't3code: ThreadErrorBanner, ChatBannerLane',
      desc: 't3code pins the error over the top of the timeline, centered and only as wide as its text (at most 48 rem), a rounded glass alert with its alert icon, the text, its buttons at size sm and ×. The composer stays clean.',
      good: 'Nothing stacks over the composer; the error is the first thing seen at the top.',
      cost: 'It covers the conversation’s top, and the eye is at the composer when a turn fails. agentZ’s other notices (limit, login) stay above the composer, so errors would be the odd one out.',
      mock: () => tcScene({ above: '', overlay: tcT3Banner(tcButton('Verify Google account', { style: 't3', h: 28, text: 13, px: 10, end: 'arrow-up-right' }) + tcButton('Retry', { style: 't3ghost', h: 28, text: 13, px: 10 })) }),
    },
  ],
});

// 2. Its buttons ------------------------------------------------------------------------------
const tcBannerWith = (callout) => tcFoot({ above: tcAboveDocked(tcErrorCard(callout)) });
TOPICS.push({
  id: 'buttons', section: 'Error banner', title: 'Its buttons', size: 'medium', rec: 'A',
  now: 'Under the error’s text, a row: “Verify Google account ↗” as an Outlined button and Retry as a Subtle one, both ButtonSize::Compact (18 px) with the default 14 px label, larger than the callout’s 12 px title and text. Copy and × sit at the top right. Zed’s error callouts put Retry (and Authenticate, Select Model…) on the title’s line as Filled buttons with 12 px labels. The mocks use B of topic 1, for the size; the buttons don’t depend on it.',
  nowImg: 'img/now-banner.png',
  issues: [
    'One button outlined, the other bare text: they don’t look like a pair.',
    '14 px labels in a callout whose title is 12 px, so the buttons are the loudest thing in it.',
    'A whole row for two buttons makes the banner three lines for a one-line error.',
  ],
  options: [
    {
      key: 'A', name: 'On the title’s line, Zed’s Filled', from: 'Zed: render_error_callout, retry_button, authenticate_button',
      desc: 'As Zed’s thread errors: the buttons go in the callout’s actions slot, on the title’s line before copy and ×. Both ButtonStyle::Filled, ButtonSize::Default (22 px), LabelSize::Small (12 px): “Verify Google account ↗” then Retry. A narrow pane wraps them under the title, as Callout’s title row does.',
      good: 'Zed’s exact error callout; the same size as the text; two lines instead of three.',
      cost: 'With a long title the line gets busy (two buttons, copy, ×).',
      mock: () => tcBannerWith(tcErrorZed({ style: '' })),
    },
    {
      key: 'B', name: 'A row under the text, both Filled', from: 'Zed: Button sizes; agentZ: the limit notice’s row',
      desc: 'Keep today’s row under the text, but both buttons are Filled, 22 px, 12 px labels, as agentZ’s limit notice already draws its own row (Outlined small + small).',
      good: 'The action sits after the reason, read in order. The title line keeps only copy and ×.',
      cost: 'Three lines tall, as today.',
      mock: () => tcBannerWith(tcCallout({ ...TC_ERROR, below: tcZed('Verify Google account', 'filled', 'arrow-up-right') + tcZed('Retry') })),
    },
    {
      key: 'C', name: 'One accented, one quiet', from: 'Zed: ButtonStyle::Tinted(Accent) (Manage Subscription), Subtle',
      desc: 'On the title’s line as A, but the way out is tinted: “Verify Google account ↗” as Zed’s Tinted(Accent) (its Manage Subscription button), Retry Subtle. Both 22 px, 12 px labels.',
      good: 'Says which to press first: verify, then retry.',
      cost: 'Retry is easy to miss; an accent button in a red callout adds a third color.',
      mock: () => tcBannerWith(tcCallout({ ...TC_ERROR, actions: tcZed('Verify Google account', 'tinted', 'arrow-up-right') + tcZed('Retry', 'subtle') })),
    },
    {
      key: 'D', name: 't3code’s alert actions', from: 't3code: ThreadErrorBanner, Button size xs',
      desc: 't3code’s banner puts its action on the right at the first line, size xs (24 px, 12 px): the main action in its default (filled) style, then a ghost ×. Here: Verify filled, Retry ghost, both xs.',
      good: 'One clear primary with Retry beside it.',
      cost: 'A solid accent button is louder than anything else agentZ draws over the composer.',
      mock: () => tcBannerWith(tcCallout({ ...TC_ERROR, copy: true, actions: tcButton('Verify Google account', { style: 't3', h: 24, text: 12, px: 8, end: 'arrow-up-right' }) + tcButton('Retry', { style: 't3ghost', h: 24, text: 12, px: 8 }) })),
    },
  ],
});

// 3. The sign-in card -------------------------------------------------------------------------
const tcSignInScene = (signIn) => tcFoot({ w: 720, h: 330, signIn: tcRows(signIn).join(''), above: '', composer: '' });
TOPICS.push({
  id: 'sign-in', section: 'Sign-in card', title: 'The sign-in card’s look', size: 'medium', rec: 'B',
  now: 'When agentZ’s sign-in to an MCP server ends mid-thread (mcp-auth topic 4), the conversation shows a card at most 608 px wide: a 1 px amber border at 35%, an amber tint at 7%, ⚠, the title at 14 px, “The agent needs it to use the server. You’ll finish it in your browser.” in 10 px placeholder text, and Authenticate as agentZ’s Primary ActionButton (28 px, 13 px semibold, accent text on a blue border). The waiting card for a server an agent just added has the same layout, neutral, with a plug in a square, Not now and Sign In. Once signed in, both settle to “Signed in to cloudflare-api ✓”.',
  nowImg: 'img/now-sign-in.png',
  issues: [
    'Amber border, amber fill, ⚠ and a blue-bordered button: four signals for one sign-in.',
    'The 28 px button is bigger than any button in the conversation; the 10 px line under the title is smaller than anything else.',
    'It doesn’t match its own waiting card, which is neutral.',
  ],
  options: [
    {
      key: 'A', name: 'Zed’s warning Callout', from: 'Zed: Callout (Severity::Warning), authenticate_button',
      desc: 'ui’s Callout as Zed draws a warning: ⚠, a 12 px title, the line in muted 12 px, Authenticate Filled 22 px with a 12 px label on the title’s line, the faint warning tint (warning.background at 20%). Boxed with the conversation’s 1 px border so it sits in the thread.',
      good: 'The same component and sizes as every other callout, including the error under it.',
      cost: 'Still a warning: next to a red error, two severities in one view.',
      mock: () => tcSignInScene(tcSignInZed()),
    },
    {
      key: 'B', name: 't3code’s sign-in card', from: 't3code: McpSignInCard.tsx',
      desc: 't3code’s card exactly: neutral (1 px border at 60%, the panel’s background, 12 px corners), the server’s icon in a 36 px tile, the title at 13 px medium, Authenticate at size xs (24 px, 12 px) at the row’s end, the line under it in muted 13 px. The same card agentZ’s waiting card is already modeled on, so both look alike.',
      good: 'No tint and no warning color: a request, not an alarm. Matches the waiting card.',
      cost: 'Taller than A and C.',
      mock: () => tcSignInScene(tcSignInT3()),
    },
    {
      key: 'C', name: 'A quiet line with a button', from: 't3code: WorkLogRow (its not-allowed and signed-in rows); Zed: Button',
      desc: 'One line in the conversation, as t3code shows a sign-in it can’t start and as agentZ shows the settled one: the plug, “cloudflare-api needs a sign-in in agentZ” in muted 12 px, and Authenticate Filled 22 px at its end. Signing in turns the same line into “Signed in to cloudflare-api ✓”.',
      good: 'The quietest; nothing moves when it settles.',
      cost: 'Drops “You’ll finish it in your browser” (the dialog says it). Easy to scroll past in a long turn.',
      mock: () => tcSignInScene(tcSignInRow()),
    },
    {
      key: 'D', name: 'Today’s, toned down', from: 'agentZ today; Zed: Button sizes',
      desc: 'Today’s layout with the amber border and fill removed: a neutral box, ⚠ kept in amber as the only color, the title at 13 px, the line at 12 px muted, Authenticate Filled 22 px with a 12 px label.',
      good: 'Least change; still marked as a warning by its icon.',
      cost: 'Not the waiting card’s look (plug, tile), so the two still differ.',
      mock: () => tcSignInScene(tcSignInQuiet()),
    },
  ],
});

// 4. Both at once -------------------------------------------------------------------------------
TOPICS.push({
  id: 'together', section: 'Both at once', title: 'How the two read together', size: 'wide', rec: 'A',
  now: 'Both show at once when a turn needs a sign-in and fails for another reason, as here: the amber sign-in card ends the conversation, and right under it the red full-width banner sits over the composer. Two warning surfaces in two styles (a rounded amber box, a square red strip) and three button styles (blue ActionButton, Outlined, bare).',
  nowImg: 'img/now-thread-foot.png',
  issues: ['Two colors of alarm a few pixels apart, neither lined up with the other or with the composer.'],
  options: [
    {
      key: 'A', name: 'One loud surface', from: 'topic 1 B + 2 A + 3 B',
      desc: 'The sign-in is t3code’s neutral card in the conversation; the error is the only tinted thing, a card at the composer’s width with Zed’s buttons on its title line. Every button 22–24 px with 12 px labels.',
      good: 'Red means the turn failed; the sign-in reads as a request. One alignment column for all three.',
      cost: 'Both are still boxes, one above the other.',
      mock: () => tcScene({ signIn: tcSignInT3(), above: tcAboveDocked(tcErrorCard()) }),
    },
    {
      key: 'B', name: 'Both Zed callouts', from: 'topic 1 A + 2 A + 3 A',
      desc: 'Zed’s Callout for both: the sign-in as a warning callout in the conversation, the error flush on the composer as Zed’s panel draws it. Same component, same button, two severities.',
      good: 'Consistent with Zed everywhere.',
      cost: 'Amber and red stacked; the flush error still runs wider than the composer.',
      mock: () => tcScene({ signIn: tcSignInZed(), above: tcAboveFlush(tcErrorZed()) }),
    },
    {
      key: 'C', name: 'A quiet line and the error card', from: 'topic 1 B + 2 A + 3 C',
      desc: 'The sign-in shrinks to a line with Authenticate; the error card sits on the composer as in A.',
      good: 'The least in the way: one box in the whole foot.',
      cost: 'The sign-in is easy to miss when the error is what catches the eye.',
      mock: () => tcScene({ signIn: tcSignInRow(), above: tcAboveDocked(tcErrorCard()) }),
    },
    {
      key: 'D', name: 'Both over the composer, in one box', from: 'Zed: the stack over the message editor (auth required, elicitations, thread error)',
      desc: 'As Zed stacks what needs you above the message editor: the sign-in leaves the conversation and joins the error in one card at the composer’s width, sign-in first, a rule between. Each keeps its own icon and buttons; × closes each.',
      good: 'Everything that needs you in one place, by the composer.',
      cost: 'Undoes mcp-auth topic 4’s pick (a notice in the thread, settling to a line there). The sign-in loses its spot next to the tool call that needed it.',
      mock: () => tcScene({ signIn: '', above: tcAboveDocked(`<div style="border:1px solid var(--b);border-radius:10px;overflow:hidden">${tcCallout({ sev: 'warn', title: TC_SIGN_IN.title, desc: TC_SIGN_IN.line, actions: tcZed('Authenticate'), copy: false, style: 'border-bottom:1px solid var(--b)' })}${tcErrorZed({ style: '' })}</div>`) }),
    },
  ],
});
