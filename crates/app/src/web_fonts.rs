//! The web app's fallback font. A browser gives a page no system fonts to fall back on, so a
//! character the bundled fonts lack (a shell prompt's ➜, a spinner's braille, Claude Code's
//! ⏺ and ⎿, a Nerd Font's icons) would show as a box. The first time one is drawn, the page
//! loads JuliaMono (SIL OFL 1.1, unmodified, as its Reserved Font Name asks), a monospaced
//! font with most of Unicode's symbols, from its own origin (`site/web/fonts`, copied there
//! by `tooling/build-web.sh`), as GPUI's `dynamic_fonts` example does; it's served beside
//! the app rather than built into it, so a page that never needs it never downloads it.

use std::borrow::Cow;

use anyhow::{Context as _, Result, ensure};
use futures::AsyncReadExt as _;
use gpui::{App, Global, Subscription, Task};
use util::ResultExt as _;

const FONT_PATH: &str = "/fonts/JuliaMono-Regular.ttf";

/// The subscription that asks for the font, until it's loaded.
struct FallbackFont {
    _missing_glyphs: Option<Subscription>,
    _download: Option<Task<()>>,
}

impl Global for FallbackFont {}

pub fn init(cx: &mut App) {
    let subscription = cx.on_missing_glyphs(|missing, cx| {
        if missing.is_empty() || cx.global::<FallbackFont>()._download.is_some() {
            return;
        }
        log::info!(
            "loading the fallback font for {:?}",
            missing.first().map(|glyph| glyph.grapheme())
        );
        let download = load(cx);
        let font = cx.global_mut::<FallbackFont>();
        // One try a page: a failed download isn't asked for again each frame.
        font._download = Some(download);
        font._missing_glyphs = None;
    });
    cx.set_global(FallbackFont {
        _missing_glyphs: Some(subscription),
        _download: None,
    });
}

fn load(cx: &mut App) -> Task<()> {
    let http_client = cx.http_client();
    cx.spawn(async move |cx| {
        let bytes: Result<Vec<u8>> = async {
            let origin = web_sys::window()
                .context("no window")?
                .location()
                .origin()
                .map_err(|error| anyhow::anyhow!("{error:?}"))?;
            let mut response = http_client
                .get(&format!("{origin}{FONT_PATH}"), Default::default(), true)
                .await?;
            ensure!(response.status().is_success(), "HTTP {}", response.status());
            let mut bytes = Vec::new();
            response.body_mut().read_to_end(&mut bytes).await?;
            ensure!(!bytes.is_empty(), "the font was empty");
            Ok(bytes)
        }
        .await;
        cx.update(|cx| {
            let added = bytes.and_then(|bytes| cx.text_system().add_fonts(vec![Cow::Owned(bytes)]));
            if added
                .context("loading the fallback font")
                .log_err()
                .is_some()
            {
                // What was drawn with boxes is drawn again with the font's glyphs.
                cx.refresh_windows();
            }
        });
    })
}
