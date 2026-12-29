# Looks and logins, December 29: design decisions

Picked on the design board (`design/december-29/`, served by `design-board`). Each section is the spec for that part: build the picked option as described, with the comments applied. Generated from `choices.json`; don't edit by hand.

**Status: open.** 36 of 37 topics settled; still open: 11.1 The last line of a card.

## 1. 1. The sign-in dialog: A. One column

*Logging in*

**Today:** The Sign In / Create Account switch is squeezed beside the title, the button is blue on blue, and errors land in the gray foot: a failing web server shows its raw HTML there.

**A. One column**: One thing to do and one full button. The other way in is a line under it, and a mistake shows under its field.

## 2. 3. Logging in to an agent: A. The usual way first

*Logging in*

**Today:** The gray words are tiny, two different ways share one icon, and nothing says which way most people use: Codex lists its API key first.

**A. The usual way first**: One big button for the way most people log in. The rest open under “Other ways”. This changes your earlier pick, where no way stood out.

## 3. 3b. After you pick a way: A. Every step in the same card

*Logging in*

**Today:** Back and Cancel do the same thing, and Copy Code is a tiny icon.

**A. Every step in the same card**: The same with 3 A or B. Its gray line says the way you picked. A thread only has Back; in a dialog, Cancel closes it.

## 4. 3c. Small things that go with it: A. One Log In over the composer + C. Capitals one way + B. A pairing code in boxes

*Logging in · pick any*

**Today:** Pick any.

**A. One Log In over the composer**: After a message, one button that opens the dialog, in place of a button for every way.

**C. Capitals one way**: Titles and labels are written like a sentence. Buttons and menus keep their capitals.

**B. A pairing code in boxes**: In Settings › Sharing, in the same boxes as a login code.

## 5. 2. Buttons: A. Solid

*Colors and buttons*

**Today:** Blue words on pale blue are hard to read, orange on pale orange too, and a button you can’t use yet nearly disappears. On a phone, some are solid and some are pale.

**A. Solid**: A solid main button, with words you can read. Red only where something is deleted: Log Out, Stop and Restart get the main color. The foot has the dialog’s own color, under a thin line. This changes your earlier pick of pale buttons.

## 6. 2b. One size for the switch: A. As tall as the buttons beside it

*Colors and buttons*

**Today:** It comes in three heights, and “Create Account” touches its edge.

**A. As tall as the buttons beside it**: Goes with any of the three buttons.

## 7. 4. Readable everywhere: A. The same colors, strong enough to read

*Colors and buttons*

**Today:** Many hints, status words, code comments and empty boxes are almost the color behind them. The light surfaces are the worst.

**A. The same colors, strong enough to read**: Hints stay the quietest words. Backgrounds stay too; only your own messages turn a bit grayer on the light surfaces.

## 8. 5. Themes: B. Nine more

*Colors and buttons*

**Today:** You asked for a good look in any theme. The app carries 31, but Settings offers six: the other 25 can’t be picked and are only loaded each time it starts.

**B. Nine more**: Each with its own colors, and words, statuses and lines adjusted until you can read them. There’s an accent called “Theme’s own”; you can keep Blue or any other. The rest is deleted here too.

## 9. 5b. Any of these too?: F. One Light + B. Claude Onyx + A. JetBrains Islands + E. Claude Warm + C. T3 Code

*Colors and buttons · pick any*

**Today:** Left out, as most are too close to one you’d have. Pick any you want anyway.

**F. One Light**: Clean Light with a gray sidebar.

**B. Claude Onyx**: Near Warm Studio.

**A. JetBrains Islands**: Almost Neutral Dark.

**E. Claude Warm**: Near Ember.

**C. T3 Code**: Almost Pure Black.

## 10. 6a. One button at the end of a row: A. One gray button everywhere

*Settings*

**Today:** It comes in about ten looks: bare words, outlines, blue, three heights and three text sizes. In a light theme some have no shape at all.

**A. One gray button everywhere**: One size and one gray, as the gray buttons in dialogs. Only its words turn red when it deletes something.

## 11. 6b. Agents to install, as a list: A. Rows in one frame

*Settings*

**Today:** Each agent is a loose card in a lighter color, with a blue button.

**A. Rows in one frame**: As your installed agents one page back. The version, the links and every button stay.

## 12. 6c. Create Skill looks like the other forms: A. The same frame, with Cancel and Save

*Settings*

**Today:** It’s built differently from Add MCP Server and Add Custom Agent, and has no Cancel.

**A. The same frame, with Cancel and Save**: A long description wraps, so you see all of it, and a mistake shows under its field.

## 13. 6d. Dictation’s languages fold away: A. They wait behind one row

*Settings*

**Today:** 59 languages stand between you and the shortcut and the microphone.

**A. They wait behind one row**: The ones you use still show above it. You had picked the open list.

## 14. 6e. Descriptions in one plain voice: A. Everyday words

*Settings*

**Today:** Some are Zed’s, some sound like an ad, some are a riddle.

**A. Everyday words**: Each says what the setting does. These three show the tone.

## 15. 7a. A limit looks the same everywhere: A. One meter in two sizes

*Usage*

**Today:** One and the same limit has red words and a flame under an amber bar in one place, amber words in another, and none in a third.

**A. One meter in two sizes**: The bar, the number and the warning always share one color: green is fine, amber means you’re using it too fast, red means 10% or less is left. This drops the flame and the red words you picked before.

## 16. 7a. The small mark on the bar: A. Only when you go too fast

*Usage*

**Today:** It stands where the bar would end if you used your limit evenly. Today Usage never has it and the other places always do.

**A. Only when you go too fast**: You see how far behind the mark you are. A healthy bar stays clean.

## 17. 7b. Pages with nothing to show yet: A. A short message and a button

*Usage*

**Today:** A new install shows one line in the corner, or a full page of zeros.

**A. A short message and a button**: It says what will be here and how to get there. Once there is something to show, the page looks as it does today.

## 18. 7c. Calmer chart colors: A. Made for each theme

*Usage*

**Today:** They come from a stock palette: two oranges that look alike, and a lime that nearly vanishes on light.

**A. Made for each theme**: Eight softer colors you can tell apart and see on every theme, with a thin gap between them in a bar. The bars also stand on the zero line now, not above it.

## 19. 8. Tabs in the side panel: A. Names you can read, and a list

*Side panel and lists*

**Today:** With seven tabs open, each name is down to one letter. Pointing at a tab puts the × on top of its name. Tabs can only be closed one by one, with the mouse.

**A. Names you can read, and a list**: A tab keeps room for its name. When they don’t all fit, the line scrolls, and a ⌄ shows up at the right with a list of all of them. With Close Others, Close All, File… in the + menu, and the keys shown at B.

## 20. 9. Headers: A. The same header everywhere

*Side panel and lists*

**Today:** A thread’s header says its project and its name, and a click on the name opens its menu. A terminal has another one. In a tab, a subthread’s has no menu, and a subchat or another thread has no header at all.

**A. The same header everywhere**: Project, then name. The name always opens the thread’s menu: Rename, Restart, Close and so on. A terminal’s Restart, ± and × move into its menu; Restart comes out as a button once the terminal has ended.

## 21. 10.1 Changes with nothing changed: A. It goes to “Changes vs main” by itself

*Side panel and lists*

**Today:** Ctrl-D and the panel’s icon open Changes at the latest turn. If that turn changed no files the page is empty, while Details, right beside it, says +4 −1.

**A. It goes to “Changes vs main” by itself**: You see what’s different right away, and a line at the right says why. Latest turn stays in the menu, and once you pick it, it stays.

## 22. 10.2 Two lists of files: A. Rows like the file tree’s

*Side panel and lists*

**Today:** The same files look like two different things. The list of changed files has tall, rounded rows in plain gray. The file tree has flat rows in git’s colors.

**A. Rows like the file tree’s**: Blue is changed, green is new, red is deleted. The counts stay.

## 23. 10.3 Go To, commands and New Thread: A. One window

*Side panel and lists*

**Today:** Three windows for one job: type, pick, Enter. They have three widths and three different top lines.

**A. One window**: One width, the search icon and what to type on top, and rows of one height.

## 24. 11.1 The last line of a card: None of these

*Sidebar*

**Today:** With one computer, every card ends in “This Computer”. Nothing on a card says that a thread works in its own copy of the project.

**Note:** well, i don't need the branch anymore, poople don't wanna see this shit anymore (we can still show it on the hover details, or in the thread panel or something you know

## 25. 11.2 A draft’s card: A. A last line too

*Sidebar*

**Today:** A draft is as tall as a card but holds only two lines, so there’s an empty strip under it.

**A. A last line too**: Like every other card: where it will start, and with which agent.

## 26. 11.3 Search results: A. With the status icon

*Sidebar*

**Today:** A thread that waits for you looks like any other once you search: only its time is left.

**A. With the status icon**: The card’s own icon, before the time. Point at a row for the rest, as today.

## 27. 12.1 A long message of yours: A. Cut, with “Show Full Message”

*In a conversation*

**Today:** It stays open in full, so the reply starts below the screen.

**A. Cut, with “Show Full Message”**: Over 16 lines, it shows its first 12. Find opens the rest when the word is there.

## 28. 12.2 Formulas in a reply: A. As code, exactly as written

*In a conversation*

**Today:** A formula runs into the text around it, and signs go missing from it: here the \ before the comma.

**A. As code, exactly as written**: Nothing goes missing, and you can copy it. Prices like $40 stay plain text.

## 29. 12.3 The lines between messages: A. One look

*In a conversation*

**Today:** “Context Compacted” is white, with capital letters and fainter lines. The others are gray.

**A. One look**: All gray, in plain letters, between the same lines. The fork stays a pill, as you picked.

## 30. 12.4 Settings beside another agent’s models: A. Full color, with what they’re for

*In a conversation*

**Today:** You’re in one agent’s thread and look at another’s models. Its settings are pale, as if off, but a click there changes how its new threads start.

**A. Full color, with what they’re for**: They look like settings you can change, and “For new threads” says what they’re for. Your open thread changes only when you pick a model.

## 31. 13.1 Terminal or Shell: A. Terminal, everywhere

*Names*

**Today:** The button says New Terminal and the list says Terminals, but what you get is called Shell. Three of them can’t be told apart.

**A. Terminal, everywhere**: With nothing running: “Terminal”, then “Terminal 2”. Otherwise the name of what runs, as today.

## 32. 13.2 Add Project or Open Folder: A. Add Project, everywhere

*Names*

**Today:** One thing to do, one key (Ctrl-O), two names.

**A. Add Project, everywhere**: It says what you get: a project in the list. With several computers it asks which one first.

## 33. Ideas to pick from: A. Move a thread to another machine + J. Right-click menus in terminals and files + I. Reduce motion follows the system

*New features · pick any*

**Today:** Only what you pick gets built.

**A. Move a thread to another machine**: With its conversation, its branch and its unsaved changes, and go on there. From t3code.

**J. Right-click menus in terminals and files**: Copy, Paste and so on. Today a right click does nothing there.

**I. Reduce motion follows the system**: System, On or Off, starting at System.

## 34. 14.1 Where it starts, and what it asks: A. A dialog

*Move a thread to another machine*

**Today:** You picked this feature. Today a thread stays on the machine it began on.

**A. A dialog**: From the thread’s menu, or its machine in the panel. You pick the machine and see what goes along, what stays and what stops, before anything happens.

## 35. 14.2 When it’s there: A. It waits for you

*Move a thread to another machine*

**Today:** The thread opens on the other machine by itself, under a line that says it moved.

**A. It waits for you**: As when you switch agents. Nothing is spent until you write.

## 36. 14.3 The rest: A. As drawn

*Move a thread to another machine*

**Today:** It goes with any pick above. The thread only lets go here once everything is safely there, and nothing is deleted on the old machine.

**A. As drawn**: Cloning a project that isn’t there yet, while it moves, when it can’t, the old copy, and bringing it back.

## 37. 14.4 May an agent ask for it?: A. Yes, with a card I accept

*Move a thread to another machine*

**Today:** In t3code you can write “move this to my server” and the agent shows a card you accept. Choose None if you only want the menu.

**A. Yes, with a card I accept**: It never moves by itself: nothing happens until you accept the card. Built after the rest.
