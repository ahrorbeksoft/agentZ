//! The web app's fallback font. A browser gives a page no system fonts to fall back on, so a
//! character the bundled fonts lack is drawn by the browser itself (a shell prompt's ➜, a
//! spinner's braille, Claude Code's ⏺ and ⎿), except private-use ones, which no system font
//! has: Powerline's rounded caps would show as boxes. The first time one is drawn, the page
//! loads JuliaMono (SIL OFL 1.1, unmodified, as its Reserved Font Name asks), a monospaced
//! font with most of Unicode's symbols, from its own origin (`site/web/fonts`, copied there
//! by `tooling/build-web.sh`), as GPUI's `dynamic_fonts` example does; it's served beside
//! the app rather than built into it, so a page that never needs it never downloads it.
//!
//! The bundled faces the first frame rarely draws (italics and bold code,
//! `assets::DEFERRED_FONTS`) are served beside the page too, so the module every first visit
//! downloads is smaller; they're loaded as soon as the app runs, and what was drawn in the
//! closest face meanwhile is drawn again in its own.

use std::borrow::Cow;
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use futures::AsyncReadExt as _;
use gpui::{App, Global, Subscription, Task};
use http_client::HttpClient;
use util::ResultExt as _;

const FONT_PATH: &str = "/fonts/JuliaMono-Regular.ttf";

/// The subscription that asks for the font, until it's loaded.
struct FallbackFont {
    _missing_glyphs: Option<Subscription>,
    _download: Option<Task<()>>,
    _deferred_faces: Task<()>,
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
    let deferred_faces = load_deferred_faces(cx);
    cx.set_global(FallbackFont {
        _missing_glyphs: Some(subscription),
        _download: None,
        _deferred_faces: deferred_faces,
    });
}

fn load_deferred_faces(cx: &mut App) -> Task<()> {
    let http_client = cx.http_client();
    cx.spawn(async move |cx| {
        let downloads = assets::DEFERRED_FONTS
            .iter()
            .map(|path| download(http_client.clone(), path));
        let mut faces = Vec::new();
        for (path, face) in assets::DEFERRED_FONTS
            .iter()
            .zip(futures::future::join_all(downloads).await)
        {
            if let Some(face) = face.with_context(|| format!("loading {path}")).log_err() {
                faces.push(Cow::Owned(face));
            }
        }
        if faces.is_empty() {
            return;
        }
        cx.update(|cx| {
            if cx.text_system().add_fonts(faces).log_err().is_some() {
                cx.refresh_windows();
            }
        });
    })
}

/// The file at `path` on the page's own origin.
async fn download(http_client: Arc<dyn HttpClient>, path: &str) -> Result<Vec<u8>> {
    let origin = web_sys::window()
        .context("no window")?
        .location()
        .origin()
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let mut response = http_client
        .get(&format!("{origin}{path}"), Default::default(), true)
        .await?;
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = Vec::new();
    response.body_mut().read_to_end(&mut bytes).await?;
    ensure!(!bytes.is_empty(), "{path} was empty");
    Ok(bytes)
}

fn load(cx: &mut App) -> Task<()> {
    let http_client = cx.http_client();
    cx.spawn(async move |cx| {
        let bytes = download(http_client, FONT_PATH).await;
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
