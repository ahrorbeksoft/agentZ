// Written from the drawn pictures: one topic per question, each option cut out of img/ (specs/ has the values).
{
  const shown = ({ img, w, h, name }) => img ? `<img src="${img}" width="${w}" height="${h}" alt="" style="display:block">` : `<div style="width:300px;padding:18px 20px;font:600 15px/1.4 'IBM Plex Sans',sans-serif;color:#1c1d20;background:#f3f3f1;border-radius:8px">${name}</div>`;
  const topics = [
    {
      "id": "sign-in",
      "section": "Logging in",
      "title": "1. The sign-in dialog",
      "size": "medium",
      "rec": "A",
      "now": "The Sign In / Create Account switch is squeezed beside the title, the button is blue on blue, and errors land in the gray foot: a failing web server shows its raw HTML there.",
      "nowImg": "options/01-now.png",
      "options": [
        {
          "key": "A",
          "name": "One column",
          "desc": "One thing to do and one full button. The other way in is a line under it, and a mistake shows under its field.",
          "img": "options/01-a.png",
          "w": 853,
          "h": 765
        },
        {
          "key": "B",
          "name": "Like every other dialog",
          "desc": "Title at the left, buttons at the right, as Add Machine and the rest.",
          "img": "options/01-b.png",
          "w": 493,
          "h": 359
        },
        {
          "key": "C",
          "name": "With what it’s for",
          "desc": "Says what an account gives you, beside the form. Bigger, for a dialog you see once.",
          "img": "options/01-c.png",
          "w": 693,
          "h": 381
        }
      ]
    },
    {
      "id": "agent-login",
      "section": "Logging in",
      "title": "3. Logging in to an agent",
      "size": "medium",
      "rec": "A",
      "now": "The gray words are tiny, two different ways share one icon, and nothing says which way most people use: Codex lists its API key first.",
      "nowImg": "options/03-now.png",
      "options": [
        {
          "key": "A",
          "name": "The usual way first",
          "desc": "One big button for the way most people log in. The rest open under “Other ways”. This changes your earlier pick, where no way stood out.",
          "img": "options/03-a.png",
          "w": 963,
          "h": 865
        },
        {
          "key": "B",
          "name": "Every way as an even row",
          "desc": "All ways in view and none standing out, as you picked before. Rows of one height, words you can read, and an icon for each kind.",
          "img": "options/03-b.png",
          "w": 963,
          "h": 355
        }
      ]
    },
    {
      "id": "agent-login-steps",
      "section": "Logging in",
      "title": "3b. After you pick a way",
      "size": "medium",
      "rec": "A",
      "now": "Back and Cancel do the same thing, and Copy Code is a tiny icon.",
      "nowImg": "options/03b-now.png",
      "options": [
        {
          "key": "A",
          "name": "Every step in the same card",
          "desc": "The same with 3 A or B. Its gray line says the way you picked. A thread only has Back; in a dialog, Cancel closes it.",
          "img": "options/03b-a.png",
          "w": 963,
          "h": 1397
        }
      ]
    },
    {
      "id": "login-small",
      "section": "Logging in",
      "title": "3c. Small things that go with it",
      "size": "medium",
      "rec": "ABC",
      "now": "Pick any.",
      "options": [
        {
          "key": "A",
          "name": "One Log In over the composer",
          "desc": "After a message, one button that opens the dialog, in place of a button for every way.",
          "img": "options/03c-a.png",
          "w": 739,
          "h": 369
        },
        {
          "key": "B",
          "name": "A pairing code in boxes",
          "desc": "In Settings › Sharing, in the same boxes as a login code.",
          "img": "options/03c-b.png",
          "w": 659,
          "h": 347
        },
        {
          "key": "C",
          "name": "Capitals one way",
          "desc": "Titles and labels are written like a sentence. Buttons and menus keep their capitals.",
          "img": "options/03c-c.png",
          "w": 766,
          "h": 148
        }
      ],
      "type": "multi"
    },
    {
      "id": "buttons",
      "section": "Colors and buttons",
      "title": "2. Buttons",
      "size": "narrow",
      "rec": "A",
      "now": "Blue words on pale blue are hard to read, orange on pale orange too, and a button you can’t use yet nearly disappears. On a phone, some are solid and some are pale.",
      "nowImg": "options/02-now.png",
      "options": [
        {
          "key": "A",
          "name": "Solid",
          "desc": "A solid main button, with words you can read. Red only where something is deleted: Log Out, Stop and Restart get the main color. The foot has the dialog’s own color, under a thin line. This changes your earlier pick of pale buttons.",
          "img": "options/02-a.png",
          "w": 439,
          "h": 2245
        },
        {
          "key": "B",
          "name": "Pale, with plain words",
          "desc": "Today’s pale buttons and gray foot. Only the words on the buttons change: they take the color of normal text.",
          "img": "options/02-b.png",
          "w": 441,
          "h": 2245
        },
        {
          "key": "C",
          "name": "Pale, with stronger words",
          "desc": "Today’s look. The colored words get lighter or darker until you can read them, so they’re no longer quite your accent.",
          "img": "options/02-c.png",
          "w": 441,
          "h": 2245
        }
      ]
    },
    {
      "id": "switch",
      "section": "Colors and buttons",
      "title": "2b. One size for the switch",
      "size": "medium",
      "rec": "A",
      "now": "It comes in three heights, and “Create Account” touches its edge.",
      "nowImg": "options/02b-now.png",
      "options": [
        {
          "key": "A",
          "name": "As tall as the buttons beside it",
          "desc": "Goes with any of the three buttons.",
          "img": "options/02b-a.png",
          "w": 504,
          "h": 192
        }
      ]
    },
    {
      "id": "readable",
      "section": "Colors and buttons",
      "title": "4. Readable everywhere",
      "size": "medium",
      "rec": "A",
      "now": "Many hints, status words, code comments and empty boxes are almost the color behind them. The light surfaces are the worst.",
      "nowImg": "options/04-now.png",
      "options": [
        {
          "key": "A",
          "name": "The same colors, strong enough to read",
          "desc": "Hints stay the quietest words. Backgrounds stay too; only your own messages turn a bit grayer on the light surfaces.",
          "img": "options/04-a.png",
          "w": 708,
          "h": 2701
        }
      ]
    },
    {
      "id": "themes",
      "section": "Colors and buttons",
      "title": "5. Themes",
      "size": "wide",
      "rec": "B",
      "now": "You asked for a good look in any theme. The app carries 31, but Settings offers six: the other 25 can’t be picked and are only loaded each time it starts.",
      "options": [
        {
          "key": "A",
          "name": "Keep the six",
          "desc": "Settings stays as it is today. The themes nobody can pick are deleted.",
          "img": "options/05-a.png",
          "w": 657,
          "h": 247
        },
        {
          "key": "B",
          "name": "Nine more",
          "desc": "Each with its own colors, and words, statuses and lines adjusted until you can read them. There’s an accent called “Theme’s own”; you can keep Blue or any other. The rest is deleted here too.",
          "img": "options/05-b.png",
          "w": 1439,
          "h": 1641
        }
      ]
    },
    {
      "id": "themes-more",
      "section": "Colors and buttons",
      "title": "5b. Any of these too?",
      "size": "narrow",
      "rec": "",
      "now": "Left out, as most are too close to one you’d have. Pick any you want anyway.",
      "options": [
        {
          "key": "A",
          "name": "JetBrains Islands",
          "desc": "Almost Neutral Dark.",
          "img": "options/05b-0.png",
          "w": 223,
          "h": 171
        },
        {
          "key": "B",
          "name": "Claude Onyx",
          "desc": "Near Warm Studio.",
          "img": "options/05b-1.png",
          "w": 223,
          "h": 171
        },
        {
          "key": "C",
          "name": "T3 Code",
          "desc": "Almost Pure Black.",
          "img": "options/05b-2.png",
          "w": 223,
          "h": 171
        },
        {
          "key": "D",
          "name": "T3 Chat",
          "desc": "Plum. Its pink looks like an error.",
          "img": "options/05b-3.png",
          "w": 223,
          "h": 171
        },
        {
          "key": "E",
          "name": "Claude Warm",
          "desc": "Near Ember.",
          "img": "options/05b-4.png",
          "w": 223,
          "h": 171
        },
        {
          "key": "F",
          "name": "One Light",
          "desc": "Clean Light with a gray sidebar.",
          "img": "options/05b-5.png",
          "w": 223,
          "h": 171
        }
      ],
      "type": "multi"
    },
    {
      "id": "settings-a",
      "section": "Settings",
      "title": "6a. One button at the end of a row",
      "size": "medium",
      "rec": "A",
      "now": "It comes in about ten looks: bare words, outlines, blue, three heights and three text sizes. In a light theme some have no shape at all.",
      "nowImg": "options/06a-now.png",
      "options": [
        {
          "key": "A",
          "name": "One gray button everywhere",
          "desc": "One size and one gray, as the gray buttons in dialogs. Only its words turn red when it deletes something.",
          "img": "options/06a-a.png",
          "w": 692,
          "h": 637
        }
      ]
    },
    {
      "id": "settings-b",
      "section": "Settings",
      "title": "6b. Agents to install, as a list",
      "size": "medium",
      "rec": "A",
      "now": "Each agent is a loose card in a lighter color, with a blue button.",
      "nowImg": "options/06b-now.png",
      "options": [
        {
          "key": "A",
          "name": "Rows in one frame",
          "desc": "As your installed agents one page back. The version, the links and every button stay.",
          "img": "options/06b-a.png",
          "w": 692,
          "h": 451
        }
      ]
    },
    {
      "id": "settings-c",
      "section": "Settings",
      "title": "6c. Create Skill looks like the other forms",
      "size": "medium",
      "rec": "A",
      "now": "It’s built differently from Add MCP Server and Add Custom Agent, and has no Cancel.",
      "nowImg": "options/06c-now.png",
      "options": [
        {
          "key": "A",
          "name": "The same frame, with Cancel and Save",
          "desc": "A long description wraps, so you see all of it, and a mistake shows under its field.",
          "img": "options/06c-a.png",
          "w": 692,
          "h": 699
        }
      ]
    },
    {
      "id": "settings-d",
      "section": "Settings",
      "title": "6d. Dictation’s languages fold away",
      "size": "medium",
      "rec": "A",
      "now": "59 languages stand between you and the shortcut and the microphone.",
      "nowImg": "options/06d-now.png",
      "options": [
        {
          "key": "A",
          "name": "They wait behind one row",
          "desc": "The ones you use still show above it. You had picked the open list.",
          "img": "options/06d-a.png",
          "w": 692,
          "h": 945
        }
      ]
    },
    {
      "id": "settings-e",
      "section": "Settings",
      "title": "6e. Descriptions in one plain voice",
      "size": "medium",
      "rec": "A",
      "now": "Some are Zed’s, some sound like an ad, some are a riddle.",
      "nowImg": "options/06e-now.png",
      "options": [
        {
          "key": "A",
          "name": "Everyday words",
          "desc": "Each says what the setting does. These three show the tone.",
          "img": "options/06e-a.png",
          "w": 692,
          "h": 235
        }
      ]
    },
    {
      "id": "limits",
      "section": "Usage",
      "title": "7a. A limit looks the same everywhere",
      "size": "medium",
      "rec": "A",
      "now": "One and the same limit has red words and a flame under an amber bar in one place, amber words in another, and none in a third.",
      "nowImg": "options/07a-now.png",
      "options": [
        {
          "key": "A",
          "name": "One meter in two sizes",
          "desc": "The bar, the number and the warning always share one color: green is fine, amber means you’re using it too fast, red means 10% or less is left. This drops the flame and the red words you picked before.",
          "img": "options/07a-a.png",
          "w": 692,
          "h": 1157
        }
      ]
    },
    {
      "id": "limit-mark",
      "section": "Usage",
      "title": "7a. The small mark on the bar",
      "size": "narrow",
      "rec": "A",
      "now": "It stands where the bar would end if you used your limit evenly. Today Usage never has it and the other places always do.",
      "options": [
        {
          "key": "A",
          "name": "Only when you go too fast",
          "desc": "You see how far behind the mark you are. A healthy bar stays clean.",
          "img": "options/07m-a.png",
          "w": 458,
          "h": 93
        },
        {
          "key": "B",
          "name": "Always",
          "desc": "As in the list and beside a thread today, which you picked.",
          "img": "options/07m-b.png",
          "w": 458,
          "h": 93
        },
        {
          "key": "C",
          "name": "Never",
          "desc": "As in Usage today. The color and the words say enough.",
          "img": "options/07m-c.png",
          "w": 458,
          "h": 93
        }
      ]
    },
    {
      "id": "usage-empty",
      "section": "Usage",
      "title": "7b. Pages with nothing to show yet",
      "size": "medium",
      "rec": "A",
      "now": "A new install shows one line in the corner, or a full page of zeros.",
      "nowImg": "options/07b-now.png",
      "options": [
        {
          "key": "A",
          "name": "A short message and a button",
          "desc": "It says what will be here and how to get there. Once there is something to show, the page looks as it does today.",
          "img": "options/07b-a.png",
          "w": 692,
          "h": 872
        }
      ]
    },
    {
      "id": "chart-colors",
      "section": "Usage",
      "title": "7c. Calmer chart colors",
      "size": "medium",
      "rec": "A",
      "now": "They come from a stock palette: two oranges that look alike, and a lime that nearly vanishes on light.",
      "nowImg": "options/07c-now.png",
      "options": [
        {
          "key": "A",
          "name": "Made for each theme",
          "desc": "Eight softer colors you can tell apart and see on every theme, with a thin gap between them in a bar. The bars also stand on the zero line now, not above it.",
          "img": "options/07c-a.png",
          "w": 692,
          "h": 835
        }
      ]
    },
    {
      "id": "tabs",
      "section": "Side panel and lists",
      "title": "8. Tabs in the side panel",
      "size": "medium",
      "rec": "A",
      "now": "With seven tabs open, each name is down to one letter. Pointing at a tab puts the × on top of its name. Tabs can only be closed one by one, with the mouse.",
      "nowImg": "options/08-now.png",
      "options": [
        {
          "key": "A",
          "name": "Names you can read, and a list",
          "desc": "A tab keeps room for its name. When they don’t all fit, the line scrolls, and a ⌄ shows up at the right with a list of all of them. With Close Others, Close All, File… in the + menu, and the keys shown at B.",
          "img": "options/08-a.png",
          "w": 591,
          "h": 925
        },
        {
          "key": "B",
          "name": "The same, without the list",
          "desc": "As in Zed: you scroll, or use the keys. One button less, but with 14 tabs you scroll a lot. Both get Zed’s keys and middle click.",
          "img": "options/08-b.png",
          "w": 591,
          "h": 295
        }
      ]
    },
    {
      "id": "headers",
      "section": "Side panel and lists",
      "title": "9. Headers",
      "size": "medium",
      "rec": "A",
      "now": "A thread’s header says its project and its name, and a click on the name opens its menu. A terminal has another one. In a tab, a subthread’s has no menu, and a subchat or another thread has no header at all.",
      "nowImg": "options/09-now.png",
      "options": [
        {
          "key": "A",
          "name": "The same header everywhere",
          "desc": "Project, then name. The name always opens the thread’s menu: Rename, Restart, Close and so on. A terminal’s Restart, ± and × move into its menu; Restart comes out as a button once the terminal has ended.",
          "img": "options/09-a.png",
          "w": 591,
          "h": 1169
        },
        {
          "key": "B",
          "name": "Only what’s missing",
          "desc": "The terminal gets the project and name, and keeps its three buttons. A subchat gets the subthread’s line. Another thread gets none: its menu is on the right click of its tab.",
          "img": "options/09-b.png",
          "w": 591,
          "h": 470
        }
      ]
    },
    {
      "id": "changes-empty",
      "section": "Side panel and lists",
      "title": "10.1 Changes with nothing changed",
      "size": "medium",
      "rec": "A",
      "now": "Ctrl-D and the panel’s icon open Changes at the latest turn. If that turn changed no files the page is empty, while Details, right beside it, says +4 −1.",
      "nowImg": "options/101-now.png",
      "options": [
        {
          "key": "A",
          "name": "It goes to “Changes vs main” by itself",
          "desc": "You see what’s different right away, and a line at the right says why. Latest turn stays in the menu, and once you pick it, it stays.",
          "img": "options/101-a.png",
          "w": 592,
          "h": 306
        },
        {
          "key": "B",
          "name": "A button under the line",
          "desc": "It stays at the latest turn, and one click shows the rest.",
          "img": "options/101-b.png",
          "w": 592,
          "h": 306
        }
      ]
    },
    {
      "id": "file-lists",
      "section": "Side panel and lists",
      "title": "10.2 Two lists of files",
      "size": "medium",
      "rec": "A",
      "now": "The same files look like two different things. The list of changed files has tall, rounded rows in plain gray. The file tree has flat rows in git’s colors.",
      "nowImg": "options/102-now.png",
      "options": [
        {
          "key": "A",
          "name": "Rows like the file tree’s",
          "desc": "Blue is changed, green is new, red is deleted. The counts stay.",
          "img": "options/102-a.png",
          "w": 592,
          "h": 231
        }
      ]
    },
    {
      "id": "pickers",
      "section": "Side panel and lists",
      "title": "10.3 Go To, commands and New Thread",
      "size": "medium",
      "rec": "A",
      "now": "Three windows for one job: type, pick, Enter. They have three widths and three different top lines.",
      "nowImg": "options/103-now.png",
      "options": [
        {
          "key": "A",
          "name": "One window",
          "desc": "One width, the search icon and what to type on top, and rows of one height.",
          "img": "options/103-a.png",
          "w": 623,
          "h": 711
        }
      ]
    },
    {
      "id": "card-line",
      "section": "Sidebar",
      "title": "11.1 The last line of a card",
      "size": "medium",
      "rec": "A",
      "now": "With one computer, every card ends in “This Computer”. Nothing on a card says that a thread works in its own copy of the project.",
      "nowImg": "options/111-now.png",
      "options": [
        {
          "key": "A",
          "name": "The branch",
          "desc": "Where the thread works. The mark says whether it has its own copy of the project. With several computers, a thread on another one names it first; no name means this one.",
          "img": "options/111-a.png",
          "w": 745,
          "h": 407
        }
      ]
    },
    {
      "id": "draft-card",
      "section": "Sidebar",
      "title": "11.2 A draft’s card",
      "size": "narrow",
      "rec": "A",
      "now": "A draft is as tall as a card but holds only two lines, so there’s an empty strip under it.",
      "nowImg": "options/112-now.png",
      "options": [
        {
          "key": "A",
          "name": "A last line too",
          "desc": "Like every other card: where it will start, and with which agent.",
          "img": "options/112-a.png",
          "w": 293,
          "h": 315
        },
        {
          "key": "B",
          "name": "Only as tall as its two lines",
          "desc": "A little shorter. It’s then the one card with another height.",
          "img": "options/112-b.png",
          "w": 293,
          "h": 167
        }
      ]
    },
    {
      "id": "search-status",
      "section": "Sidebar",
      "title": "11.3 Search results",
      "size": "medium",
      "rec": "A",
      "now": "A thread that waits for you looks like any other once you search: only its time is left.",
      "nowImg": "options/113-now.png",
      "options": [
        {
          "key": "A",
          "name": "With the status icon",
          "desc": "The card’s own icon, before the time. Point at a row for the rest, as today.",
          "img": "options/113-a.png",
          "w": 611,
          "h": 343
        }
      ]
    },
    {
      "id": "long-message",
      "section": "In a conversation",
      "title": "12.1 A long message of yours",
      "size": "medium",
      "rec": "A",
      "now": "It stays open in full, so the reply starts below the screen.",
      "nowImg": "options/121-now.png",
      "options": [
        {
          "key": "A",
          "name": "Cut, with “Show Full Message”",
          "desc": "Over 16 lines, it shows its first 12. Find opens the rest when the word is there.",
          "img": "options/121-a.png",
          "w": 563,
          "h": 886
        }
      ]
    },
    {
      "id": "formulas",
      "section": "In a conversation",
      "title": "12.2 Formulas in a reply",
      "size": "medium",
      "rec": "A",
      "now": "A formula runs into the text around it, and signs go missing from it: here the \\ before the comma.",
      "nowImg": "options/122-now.png",
      "options": [
        {
          "key": "A",
          "name": "As code, exactly as written",
          "desc": "Nothing goes missing, and you can copy it. Prices like $40 stay plain text.",
          "img": "options/122-a.png",
          "w": 563,
          "h": 153
        },
        {
          "key": "B",
          "name": "Drawn, as in a book",
          "desc": "Much nicer, but a big piece of work. It can come after A.",
          "img": "options/122-b.png",
          "w": 563,
          "h": 155
        }
      ]
    },
    {
      "id": "dividers",
      "section": "In a conversation",
      "title": "12.3 The lines between messages",
      "size": "medium",
      "rec": "A",
      "now": "“Context Compacted” is white, with capital letters and fainter lines. The others are gray.",
      "nowImg": "options/123-now.png",
      "options": [
        {
          "key": "A",
          "name": "One look",
          "desc": "All gray, in plain letters, between the same lines. The fork stays a pill, as you picked.",
          "img": "options/123-a.png",
          "w": 563,
          "h": 395
        }
      ]
    },
    {
      "id": "other-agent",
      "section": "In a conversation",
      "title": "12.4 Settings beside another agent’s models",
      "size": "medium",
      "rec": "A",
      "now": "You’re in one agent’s thread and look at another’s models. Its settings are pale, as if off, but a click there changes how its new threads start.",
      "nowImg": "options/124-now.png",
      "options": [
        {
          "key": "A",
          "name": "Full color, with what they’re for",
          "desc": "They look like settings you can change, and “For new threads” says what they’re for. Your open thread changes only when you pick a model.",
          "img": "options/124-a.png",
          "w": 513,
          "h": 333
        }
      ]
    },
    {
      "id": "terminal-name",
      "section": "Names",
      "title": "13.1 Terminal or Shell",
      "size": "narrow",
      "rec": "A",
      "now": "The button says New Terminal and the list says Terminals, but what you get is called Shell. Three of them can’t be told apart.",
      "nowImg": "options/131-now.png",
      "options": [
        {
          "key": "A",
          "name": "Terminal, everywhere",
          "desc": "With nothing running: “Terminal”, then “Terminal 2”. Otherwise the name of what runs, as today.",
          "img": "options/131-a.png",
          "w": 347,
          "h": 487
        },
        {
          "key": "B",
          "name": "Shell, with numbers",
          "desc": "The smallest change: only the numbers are new.",
          "img": "options/131-b.png",
          "w": 283,
          "h": 245
        }
      ]
    },
    {
      "id": "add-project-name",
      "section": "Names",
      "title": "13.2 Add Project or Open Folder",
      "size": "narrow",
      "rec": "A",
      "now": "One thing to do, one key (Ctrl-O), two names.",
      "nowImg": "options/132-now.png",
      "options": [
        {
          "key": "A",
          "name": "Add Project, everywhere",
          "desc": "It says what you get: a project in the list. With several computers it asks which one first.",
          "img": "options/132-a.png",
          "w": 347,
          "h": 304
        },
        {
          "key": "B",
          "name": "Open Folder, everywhere",
          "desc": "What other editors call it. You pick a folder, and it becomes a project.",
          "img": "options/132-b.png",
          "w": 267,
          "h": 193
        }
      ]
    },
    {
      "id": "ideas",
      "section": "New features",
      "title": "Ideas to pick from",
      "size": "narrow",
      "rec": "",
      "now": "Only what you pick gets built.",
      "options": [
        {
          "key": "A",
          "name": "Move a thread to another machine",
          "desc": "With its conversation, its branch and its unsaved changes, and go on there. From t3code."
        },
        {
          "key": "B",
          "name": "A thread knows its pull request",
          "desc": "It shows its checks and review, and wakes its agent when a check fails or someone comments. From t3code."
        },
        {
          "key": "C",
          "name": "Add a project from a link",
          "desc": "Paste a repository link, any page of it, and it’s cloned to the machine you pick. From t3code."
        },
        {
          "key": "D",
          "name": "Write the commit message for me",
          "desc": "From the changes and the repository’s own style. From t3code."
        },
        {
          "key": "E",
          "name": "Generated files last",
          "desc": "Changes puts lock files and the like at the end, folded. From t3code."
        },
        {
          "key": "F",
          "name": "The / menu finds any command",
          "desc": "By any part of its name. Today it shows the first eight that start with what you type. From t3code."
        },
        {
          "key": "G",
          "name": "Open in Panel",
          "desc": "In a thread’s right-click menu: opens it beside the open one. Today only dragging its card does."
        },
        {
          "key": "H",
          "name": "A new project opens a new thread",
          "desc": "Today nothing shows that adding it worked."
        },
        {
          "key": "I",
          "name": "Reduce motion follows the system",
          "desc": "System, On or Off, starting at System."
        },
        {
          "key": "J",
          "name": "Right-click menus in terminals and files",
          "desc": "Copy, Paste and so on. Today a right click does nothing there."
        }
      ],
      "type": "multi"
    },
    {
      "id": "move-start",
      "section": "Move a thread to another machine",
      "title": "14.1 Where it starts, and what it asks",
      "size": "large",
      "rec": "A",
      "now": "You picked this feature. Today a thread stays on the machine it began on.",
      "nowImg": "options/141-now.png",
      "options": [
        {
          "key": "A",
          "name": "A dialog",
          "desc": "From the thread’s menu, or its machine in the panel. You pick the machine and see what goes along, what stays and what stops, before anything happens.",
          "img": "options/141-a.png",
          "w": 840,
          "h": 404
        },
        {
          "key": "B",
          "name": "Straight from the menu",
          "desc": "One click and it goes. What stays or stops here you only hear afterwards.",
          "img": "options/141-b.png",
          "w": 561,
          "h": 237
        }
      ]
    },
    {
      "id": "move-arrive",
      "section": "Move a thread to another machine",
      "title": "14.2 When it’s there",
      "size": "medium",
      "rec": "A",
      "now": "The thread opens on the other machine by itself, under a line that says it moved.",
      "options": [
        {
          "key": "A",
          "name": "It waits for you",
          "desc": "As when you switch agents. Nothing is spent until you write.",
          "img": "options/142-a.png",
          "w": 561,
          "h": 341
        },
        {
          "key": "B",
          "name": "The agent goes on at once",
          "desc": "It’s told “Continue where you left off”, as in t3code. On a finished thread that spends usage for nothing.",
          "img": "options/142-b.png",
          "w": 561,
          "h": 341
        }
      ]
    },
    {
      "id": "move-rest",
      "section": "Move a thread to another machine",
      "title": "14.3 The rest",
      "size": "large",
      "rec": "A",
      "now": "It goes with any pick above. The thread only lets go here once everything is safely there, and nothing is deleted on the old machine.",
      "options": [
        {
          "key": "A",
          "name": "As drawn",
          "desc": "Cloning a project that isn’t there yet, while it moves, when it can’t, the old copy, and bringing it back.",
          "img": "options/143-a.png",
          "w": 1149,
          "h": 879
        }
      ]
    },
    {
      "id": "move-by-agent",
      "section": "Move a thread to another machine",
      "title": "14.4 May an agent ask for it?",
      "size": "narrow",
      "rec": "",
      "now": "In t3code you can write “move this to my server” and the agent shows a card you accept. Choose None if you only want the menu.",
      "options": [
        {
          "key": "A",
          "name": "Yes, with a card I accept",
          "desc": "It never moves by itself: nothing happens until you accept the card. Built after the rest."
        }
      ]
    },
    {
      "id": "app-levels",
      "section": "Use agentZ from another app",
      "title": "15.1 What you can let an app do",
      "size": "large",
      "rec": "A",
      "now": "You asked for one address for your whole account, for Claude Code, Codex, claude.ai and ChatGPT. This page opens when you add it. Nothing is picked for you, and it takes your password each time.",
      "options": [
        {
          "key": "A",
          "name": "Look, or everything",
          "desc": "Two choices, and each does what it says. With Full access an app can do what your own agents can, so a bad web page it reads could talk it into running something.",
          "img": "options/151-a.png",
          "w": 1003,
          "h": 643
        },
        {
          "key": "B",
          "name": "With a step between",
          "desc": "For an app you’d let start work but not run commands. It can’t write in threads whose agent doesn’t ask you, like Claude in Auto or Bypass. More to build.",
          "img": "options/151-b.png",
          "w": 493,
          "h": 674
        }
      ]
    },
    {
      "id": "app-place",
      "section": "Use agentZ from another app",
      "title": "15.2 Where you find it",
      "size": "medium",
      "rec": "A",
      "now": "Settings › Account lists your devices. Apps can’t connect yet.",
      "nowImg": "options/152-now.png",
      "options": [
        {
          "key": "A",
          "name": "In Settings › Account",
          "desc": "Beside your signed-in devices: both are what can get in with your account.",
          "img": "options/152-a.png",
          "w": 731,
          "h": 407
        },
        {
          "key": "B",
          "name": "A page of its own",
          "desc": "One more page in Settings. Easier to find, but nearly empty with one app.",
          "img": "options/152-b.png",
          "w": 851,
          "h": 278
        }
      ]
    },
    {
      "id": "app-rest",
      "section": "Use agentZ from another app",
      "title": "15.3 The rest",
      "size": "large",
      "rec": "A",
      "now": "It goes with any pick above.",
      "options": [
        {
          "key": "A",
          "name": "As drawn",
          "desc": "How you connect each app, a switch for each machine, and how you see what an app started and did.",
          "img": "options/153-a.png",
          "w": 1152,
          "h": 1405
        }
      ]
    }
  ];
  for (const topic of topics) {
    for (const option of topic.options) option.mock = () => shown(option);
    TOPICS.push(topic);
  }
}
