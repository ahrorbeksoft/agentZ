# 1. The sign-in dialog (settles w1-21, w1-24, w1-25; w1-5's words)

`crates/app/src/user_account_modal.rs`. All options keep: Sign In, Create Account (invite code, username, password,
confirm), Remember me in a browser, Change Password, the first-sync choice, Enter, Escape, Tab, the sheet on a phone.

A: 360 px wide card, 26 px side and top padding, centered head: app icon 40 px, title 16 px semibold ("Sign in to
agentZ" / "Create your account"), one 12.5 px muted line. Labels over fields (12.5 px muted), no placeholders, 34 px
fields, an eye button in password fields. One full-width 36 px main button. Under it "New here? Create an account" /
"Have an account? Sign in" (accent link, a real button for the keyboard). Foot: a hairline and "Only your password opens
it. It can't be reset." with a lock. Errors under the field they're about, with the field's border in `error`; an error
of no field (no network, server down) under the button in plain words ("Can't reach agent.1lc.uz. Check your connection.");
the text of a server's page never shows. The dialog keeps its height while signing in: the button says "Signing in…".
No Cancel button: Escape, a click outside, and an × at the top right on hover as other cards have.
B: 440 px, left-aligned title, Cancel and main button at the right, "Create an account" link at the left of the same line.
C: 640 px, A's form at the right, what an account is for at the left.
