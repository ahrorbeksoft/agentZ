//! The page a browser lands on after a sign-in: an MCP server's, from the server's own listener
//! or the app's, or an agent's login that came back to the app. It's in the app's theme, and
//! complete in itself: it loads nothing and runs nothing, and what it's given is only text.

use crate::artifacts::PageTheme;

/// What [`sign_in_page`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignInOutcome<'a> {
    pub worked: bool,
    pub title: &'a str,
    pub message: &'a str,
}

/// agentZ's own colors, for a machine no app has sent its theme to.
const LIGHT: &str = "--background:#ffffff;--panel:#f7f8fa;--border:#dfe1e5;--text:#1e1f22;\
                     --muted:#6c707e;--success:#208a3c;--error:#cc3645;";
const DARK: &str = "--background:#1e1f22;--panel:#2b2d30;--border:#393b40;--text:#dfe1e5;\
                    --muted:#9da0a8;--success:#73bd79;--error:#e37774;";

pub fn sign_in_page(theme: &PageTheme, outcome: SignInOutcome) -> String {
    let title = escape(outcome.title);
    let message = escape(outcome.message);
    // Without a theme from an app, the page follows the browser's.
    let colors = if theme.variables.is_empty() {
        format!(
            ":root{{color-scheme:light dark;{LIGHT}}}\
             @media (prefers-color-scheme:dark){{:root{{{DARK}}}}}"
        )
    } else {
        // An app that named only some of the colors leaves the others to agentZ's.
        let missing = if theme.dark { DARK } else { LIGHT };
        format!(":root{{{missing}}}{}", theme.root_style())
    };
    let (color, shape) = if outcome.worked {
        ("--success", r#"<path d="M20 6 9 17l-5-5"/>"#)
    } else {
        ("--error", r#"<path d="M18 6 6 18M6 6l12 12"/>"#)
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — agentZ</title>
<style>
{colors}
* {{ box-sizing: border-box; margin: 0; }}
body {{ min-height: 100vh; display: flex; align-items: center; justify-content: center; padding: 16px; background: var(--background); color: var(--text); font: 14px/1.5 var(--font-sans, system-ui, sans-serif); }}
main {{ width: 100%; max-width: 380px; padding: 28px 24px; text-align: center; background: var(--panel); border: 1px solid var(--border); border-radius: 10px; overflow-wrap: anywhere; }}
svg {{ width: 28px; height: 28px; margin-bottom: 12px; fill: none; stroke: var({color}); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }}
h1 {{ font-size: 16px; font-weight: 600; margin-bottom: 4px; }}
p {{ color: var(--muted); }}
</style>
</head>
<body>
<main>
<svg viewBox="0 0 24 24" aria-hidden="true">{shape}</svg>
<h1>{title}</h1>
<p>{message}</p>
</main>
</body>
</html>
"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server's name is whatever its settings say, and a theme comes from a file: neither
    /// can put markup in the page.
    #[test]
    fn names_and_colors_cant_add_markup() {
        let theme = PageTheme {
            dark: true,
            variables: vec![
                ("--background".into(), "#101010".into()),
                ("--text".into(), "red}</style><script>".into()),
            ],
            ..PageTheme::default()
        };
        let page = sign_in_page(
            &theme,
            SignInOutcome {
                worked: true,
                title: "Signed in to <script>alert(1)</script>",
                message: "\"a\" & <b>",
            },
        );
        assert!(!page.contains("<script>"), "{page}");
        assert!(page.contains("Signed in to &lt;script&gt;"));
        assert!(page.contains("&quot;a&quot; &amp; &lt;b&gt;"));
        assert!(page.contains("--background:#101010;"));
    }

    /// Without an app's theme the page follows the browser's; with one it doesn't.
    #[test]
    fn only_a_page_without_a_theme_follows_the_browsers() {
        let outcome = SignInOutcome {
            worked: false,
            title: "a",
            message: "b",
        };
        let themed = PageTheme {
            dark: true,
            variables: vec![("--background".into(), "#101010".into())],
            ..PageTheme::default()
        };
        let follows =
            |theme: &PageTheme| sign_in_page(theme, outcome).contains("prefers-color-scheme");
        assert!(follows(&PageTheme::default()));
        assert!(!follows(&themed));
    }
}
