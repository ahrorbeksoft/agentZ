//! Dictation in the web app: the browser's microphone, resampled to 16 kHz as the helper
//! records it, and the recognizer's worker (`site/web/dictation-worker.js`, which runs
//! `crates/speech_worker`), which keeps the model files in the browser's Cache Storage and
//! recognizes off the page's thread. What the worker tells comes back through [`WorkerEvent`]s.

use std::cell::RefCell;

use anyhow::{Result, anyhow};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use gpui::App;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::*;

use super::{ErrorCode, InputDeviceInfo, Inventory, PermissionStatus, SourceEvent, Support};

#[wasm_bindgen(inline_js = r#"
export function agentzRecord(deviceId, onEvent) {
  const state = { stopped: false, cancelled: false, finish: null };
  onEvent("languages", JSON.stringify(navigator.languages?.length ? navigator.languages : [navigator.language]));
  (async () => {
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          deviceId: deviceId ? { exact: deviceId } : undefined,
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
        },
      });
    } catch (error) {
      const blocked = error?.name === "NotAllowedError" || error?.name === "SecurityError";
      onEvent("error", blocked ? "microphone-blocked" : "microphone-failed", String(error?.message ?? error));
      return;
    }
    if (state.cancelled || state.stopped) {
      stream.getTracks().forEach((track) => track.stop());
      if (state.stopped && !state.cancelled) onEvent("stopped");
      return;
    }
    const context = new AudioContext();
    const source = context.createMediaStreamSource(stream);
    const processor = context.createScriptProcessor(4096, 1, 1);
    // Linear resampling to 16 kHz, carrying the last sample and the position across blocks.
    const step = context.sampleRate / 16000;
    let previous = 0;
    let position = 0;
    processor.onaudioprocess = (event) => {
      if (state.cancelled) return;
      const input = event.inputBuffer.getChannelData(0);
      const out = [];
      while (position < input.length) {
        const index = Math.floor(position);
        const fraction = position - index;
        const left = index === 0 ? previous : input[index - 1];
        const right = input[index];
        out.push(left + (right - left) * fraction);
        position += step;
      }
      position -= input.length;
      previous = input[input.length - 1];
      let sum = 0;
      for (const sample of input) sum += sample * sample;
      const rms = Math.sqrt(sum / input.length);
      onEvent("level", Math.min(1, Math.sqrt(rms) * 1.6));
      onEvent("audio", new Float32Array(out));
    };
    source.connect(processor);
    processor.connect(context.destination);
    state.finish = () => {
      processor.onaudioprocess = null;
      processor.disconnect();
      source.disconnect();
      stream.getTracks().forEach((track) => track.stop());
      context.close();
    };
    onEvent("recording");
  })();
  return {
    stop() {
      if (state.stopped || state.cancelled) return;
      state.stopped = true;
      if (state.finish) {
        state.finish();
        onEvent("stopped");
      }
    },
    cancel() {
      if (state.cancelled) return;
      state.cancelled = true;
      if (state.finish) state.finish();
    },
  };
}

export async function agentzMicrophones() {
  let permission = "unknown";
  try {
    const status = await navigator.permissions.query({ name: "microphone" });
    permission = { granted: "authorized", denied: "denied", prompt: "not-determined" }[status.state] ?? "unknown";
  } catch {}
  let devices = [];
  try {
    devices = (await navigator.mediaDevices.enumerateDevices())
      .filter((device) => device.kind === "audioinput" && device.deviceId && device.deviceId !== "default")
      .map((device) => ({ uid: device.deviceId, name: device.label || "Microphone" }));
  } catch {}
  return JSON.stringify({ permission, devices, supported: !!navigator.mediaDevices?.getUserMedia && typeof Worker !== "undefined" });
}

// The model files the worker keeps (`site/web/dictation-worker.js`'s `cachedNames`), read
// here so that knowing them doesn't start the worker, which downloads its recognizer.
export async function agentzDictationFiles() {
  try {
    const cache = await caches.open("agentz-dictation-models");
    const keys = await cache.keys();
    return JSON.stringify(keys.map((request) => new URL(request.url).pathname.replace("/dictation-models/", "")));
  } catch {
    return "[]";
  }
}

let worker = null;
export function agentzDictationWorker(onMessage) {
  if (!worker) {
    worker = new Worker("/dictation-worker.js", { type: "module" });
    worker.onmessage = (event) => onMessage(event.data);
    worker.onerror = (event) => onMessage({ type: "error", request: "load", message: String(event.message ?? "the worker didn't load") });
  }
  return worker;
}

export function agentzPostToWorker(message) {
  if (worker) worker.postMessage(message);
}

export function agentzPostSamples(samples) {
  if (worker) worker.postMessage({ type: "push", samples }, [samples.buffer]);
}

export function agentzEndWorker() {
  if (worker) {
    worker.terminate();
    worker = null;
  }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = agentzRecord)]
    fn js_record(device_id: Option<String>, on_event: &JsValue) -> JsValue;
    #[wasm_bindgen(js_name = agentzMicrophones)]
    async fn js_microphones() -> JsValue;
    #[wasm_bindgen(js_name = agentzDictationFiles)]
    async fn js_dictation_files() -> JsValue;
    #[wasm_bindgen(js_name = agentzDictationWorker)]
    fn js_worker(on_message: &JsValue) -> JsValue;
    #[wasm_bindgen(js_name = agentzPostToWorker)]
    fn js_post(message: JsValue);
    #[wasm_bindgen(js_name = agentzPostSamples)]
    fn js_post_samples(samples: js_sys::Float32Array);
    #[wasm_bindgen(js_name = agentzEndWorker)]
    fn js_end_worker();
}

/// A recording in the browser. Dropping it cancels it.
pub(super) struct WebRecording {
    handle: JsValue,
    /// Keeps the callback the page calls alive for as long as the recording.
    _on_event: Closure<dyn Fn(JsValue, JsValue, JsValue)>,
}

impl WebRecording {
    fn call(&self, method: &str) {
        let called = js_sys::Reflect::get(&self.handle, &JsValue::from_str(method))
            .ok()
            .and_then(|function| function.dyn_into::<js_sys::Function>().ok())
            .map(|function| function.call0(&self.handle));
        if !matches!(called, Some(Ok(_))) {
            log::warn!("couldn't {method} the browser's recording");
        }
    }

    pub(super) fn stop(&mut self) {
        self.call("stop");
    }

    pub(super) fn cancel(&mut self) {
        self.call("cancel");
    }
}

impl Drop for WebRecording {
    fn drop(&mut self) {
        self.call("cancel");
    }
}

pub(super) fn record(
    microphone: Option<String>,
    events: UnboundedSender<SourceEvent>,
) -> Result<WebRecording> {
    let on_event = Closure::<dyn Fn(JsValue, JsValue, JsValue)>::new(
        move |kind: JsValue, first: JsValue, second: JsValue| {
            let event = match kind.as_string().as_deref() {
                Some("languages") => SourceEvent::Languages(
                    first
                        .as_string()
                        .and_then(|json| serde_json::from_str(&json).ok())
                        .unwrap_or_default(),
                ),
                Some("recording") => SourceEvent::Recording,
                Some("level") => SourceEvent::Level(first.as_f64().unwrap_or(0.) as f32),
                Some("audio") => SourceEvent::Audio(js_sys::Float32Array::new(&first).to_vec()),
                Some("stopped") => SourceEvent::Stopped,
                Some("error") => SourceEvent::Error {
                    code: match first.as_string().as_deref() {
                        Some("microphone-blocked") => ErrorCode::MicrophoneBlocked,
                        _ => ErrorCode::MicrophoneFailed,
                    },
                    message: second.as_string().unwrap_or_default(),
                },
                _ => return,
            };
            events.unbounded_send(event).ok();
        },
    );
    let handle = js_record(microphone, on_event.as_ref());
    if handle.is_undefined() || handle.is_null() {
        return Err(anyhow!("the browser couldn't record"));
    }
    Ok(WebRecording {
        handle,
        _on_event: on_event,
    })
}

#[derive(serde::Deserialize)]
struct Microphones {
    permission: PermissionStatus,
    devices: Vec<InputDeviceInfo>,
    supported: bool,
}

/// Looks whether the browser can record, and with which microphones.
pub(super) fn init(cx: &mut App) {
    probe(cx);
}

pub(super) fn probe(cx: &mut App) {
    cx.spawn(async move |cx| {
        let answer = js_microphones().await.as_string().unwrap_or_default();
        let microphones: Microphones = match serde_json::from_str(&answer) {
            Ok(microphones) => microphones,
            Err(error) => {
                log::warn!("couldn't read the browser's microphones: {error}");
                return;
            }
        };
        cx.update(|cx| {
            let support = if microphones.supported {
                Support::Available
            } else {
                Support::Unavailable
            };
            cx.set_global(super::DictationSupport {
                support,
                inventory: Inventory {
                    microphones: microphones.devices,
                    automatic_microphone: None,
                    microphone_permission: microphones.permission,
                },
            });
            cx.refresh_windows();
        })
    })
    .detach();
}

/// What the recognizer's worker tells.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum WorkerEvent {
    /// The model files it keeps, by their unzipped names.
    Files {
        names: Vec<String>,
    },
    /// The bytes downloaded so far; the file's size is known from its pack.
    Progress {
        name: String,
        done: u64,
    },
    Installed {
        name: String,
    },
    InstallFailed {
        name: String,
        message: String,
    },
    Started,
    Told {
        told: Told,
    },
    Error {
        request: String,
        message: String,
    },
}

/// `crates/speech_worker`'s `Told`.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Told {
    Text {
        committed: String,
        tentative: String,
        language: String,
    },
    Done {
        text: String,
        language: String,
        sure_of: Option<String>,
    },
    Failed {
        message: String,
    },
}

struct WorkerState {
    on_message: Option<Closure<dyn Fn(JsValue)>>,
    listeners: Vec<UnboundedSender<WorkerEvent>>,
}

thread_local! {
    static WORKER: RefCell<WorkerState> = const {
        RefCell::new(WorkerState { on_message: None, listeners: Vec::new() })
    };
}

/// Starts the worker if it isn't running.
fn ensure_worker() {
    WORKER.with_borrow_mut(|state| {
        let on_message = state.on_message.get_or_insert_with(|| {
            Closure::<dyn Fn(JsValue)>::new(|message: JsValue| {
                let event = match serde_wasm_json(&message) {
                    Ok(event) => event,
                    Err(error) => {
                        log::warn!("couldn't read the dictation worker: {error:#}");
                        return;
                    }
                };
                if let WorkerEvent::Error { request, message } = &event {
                    log::warn!("the dictation worker's {request} failed: {message}");
                }
                WORKER.with_borrow_mut(|state| {
                    state
                        .listeners
                        .retain(|listener| listener.unbounded_send(event.clone()).is_ok());
                });
            })
        });
        js_worker(on_message.as_ref());
    });
}

/// A message from the worker, as JSON; its `samples` never come back.
fn serde_wasm_json(message: &JsValue) -> Result<WorkerEvent> {
    let json = js_sys::JSON::stringify(message)
        .map_err(|_| anyhow!("the message isn't JSON"))?
        .as_string()
        .unwrap_or_default();
    Ok(serde_json::from_str(&json)?)
}

/// The model files the worker keeps, by their unzipped names, read without starting it: the
/// app looks for them as it starts, and the worker downloads its recognizer when it starts.
pub(crate) async fn kept_files() -> Vec<String> {
    let names = js_dictation_files().await.as_string().unwrap_or_default();
    match serde_json::from_str(&names) {
        Ok(names) => names,
        Err(error) => {
            log::warn!("couldn't read the dictation models kept: {error}");
            Vec::new()
        }
    }
}

/// Hears what the worker tells from now on.
pub(crate) fn listen() -> UnboundedReceiver<WorkerEvent> {
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    WORKER.with_borrow_mut(|state| state.listeners.push(sender));
    receiver
}

/// Sends the worker `message` (a JSON value), starting it if needed.
pub(crate) fn post(message: serde_json::Value) {
    ensure_worker();
    match js_sys::JSON::parse(&message.to_string()) {
        Ok(message) => js_post(message),
        Err(_) => log::error!("couldn't send the dictation worker a message"),
    }
}

/// Sends the worker a dictation's next samples.
pub(crate) fn post_samples(samples: &[f32]) {
    ensure_worker();
    js_post_samples(js_sys::Float32Array::from(samples));
}

/// Ends the worker, letting its models go; the next message starts it again.
pub(crate) fn end_worker() {
    js_end_worker();
}
