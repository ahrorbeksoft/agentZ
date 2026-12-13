//! Sound and speech in the web app: the page's audio plays the sounds the desktop app plays
//! with the system's player (`sound.rs`), and its speech synthesis reads replies aloud as
//! the system's voice does (`agent_view/reply_footer.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use futures::channel::oneshot;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};

thread_local! {
    /// Each sound's player, made the first time it plays, by its asset's path.
    static PLAYERS: RefCell<HashMap<&'static str, web_sys::HtmlAudioElement>> =
        RefCell::new(HashMap::new());
}

/// Plays the sound in `bytes` (the asset at `path`) at `volume`, from its start.
pub fn play_sound(
    path: &'static str,
    bytes: impl FnOnce() -> Result<Vec<u8>>,
    volume: f32,
) -> Result<()> {
    let player = PLAYERS.with(|players| -> Result<_> {
        if let Some(player) = players.borrow().get(path) {
            return Ok(player.clone());
        }
        let mime_type = if path.ends_with(".mp3") {
            "audio/mpeg"
        } else {
            "audio/wav"
        };
        let bytes = bytes()?;
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes.as_slice()));
        let properties = web_sys::BlobPropertyBag::new();
        properties.set_type(mime_type);
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &properties)
            .map_err(js_error)?;
        // Kept for as long as the page: each sound plays from it again.
        let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_error)?;
        let player = web_sys::HtmlAudioElement::new_with_src(&url).map_err(js_error)?;
        players.borrow_mut().insert(path, player.clone());
        Ok(player)
    })?;
    player.set_volume(f64::from(volume));
    player.set_current_time(0.);
    let played = player.play().map_err(js_error)?;
    // A browser that hasn't seen the user use the page yet refuses to play.
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(played).await {
            log::warn!("the browser didn't play {path}: {:#}", js_error(error));
        }
    });
    Ok(())
}

/// Reads `words` aloud with the browser's voice; dropping the future stops it.
pub fn speak(words: String) -> impl Future<Output = Result<()>> + 'static {
    let started = start_speaking(&words);
    async move {
        let (ended, mut speaking) = started?;
        let spoken = ended.await.unwrap_or(Ok(()));
        // Done: nothing left to stop.
        speaking.synthesis = None;
        spoken
    }
}

/// Stops the speech when dropped, as dropping the desktop's `say` does.
struct Speaking {
    synthesis: Option<web_sys::SpeechSynthesis>,
    _listeners: (Closure<dyn FnMut()>, Closure<dyn FnMut(web_sys::Event)>),
}

impl Drop for Speaking {
    fn drop(&mut self) {
        if let Some(synthesis) = &self.synthesis {
            synthesis.cancel();
        }
    }
}

fn start_speaking(words: &str) -> Result<(oneshot::Receiver<Result<()>>, Speaking)> {
    let synthesis = web_sys::window()
        .context("no window")?
        .speech_synthesis()
        .map_err(js_error)
        .context("this browser has no speech synthesis")?;
    let utterance = web_sys::SpeechSynthesisUtterance::new_with_text(words).map_err(js_error)?;
    let (sender, ended) = oneshot::channel();
    let sender = Rc::new(RefCell::new(Some(sender)));
    let on_end = {
        let sender = sender.clone();
        Closure::<dyn FnMut()>::new(move || {
            if let Some(sender) = sender.borrow_mut().take() {
                sender.send(Ok(())).ok();
            }
        })
    };
    let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let reason = event
            .dyn_ref::<web_sys::SpeechSynthesisErrorEvent>()
            .map(|event| format!("{:?}", event.error()))
            .unwrap_or_else(|| "it failed".into());
        if let Some(sender) = sender.borrow_mut().take() {
            sender
                .send(Err(anyhow!("the browser couldn't read it: {reason}")))
                .ok();
        }
    });
    utterance.set_onend(Some(on_end.as_ref().unchecked_ref()));
    utterance.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    // Another reply being read stops, as only one is read at a time.
    synthesis.cancel();
    synthesis.speak(&utterance);
    Ok((
        ended,
        Speaking {
            synthesis: Some(synthesis),
            _listeners: (on_end, on_error),
        },
    ))
}

fn js_error(error: JsValue) -> anyhow::Error {
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}
