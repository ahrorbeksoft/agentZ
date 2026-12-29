//! The Linux and Windows app's recorder: the microphone through cpal, opened as Zed's `audio`
//! crate opens it, mixed to mono and resampled to 16 kHz as the Mac's helper records, with the
//! system's languages (`sys-locale`) in place of the keyboard's. It runs on a thread of its
//! own, which owns the stream (cpal's isn't `Send` everywhere) and hands the session the same
//! [`SourceEvent`]s the helper does, about ten times a second.

use std::str::FromStr as _;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{ErrorKind, SampleFormat, SizedSample};
use futures::channel::mpsc::UnboundedSender;

use super::{Command, ErrorCode, InputDeviceInfo, Inventory, PermissionStatus, SourceEvent};

/// The rate the recognizer takes.
const TARGET_RATE: f64 = 16_000.;
/// How often what was heard goes to the session, as the helper sends it.
const BATCH: Duration = Duration::from_millis(100);

/// A recording's thread. Dropping it cancels the recording.
pub struct MicrophoneInput {
    commands: Option<Sender<Command>>,
}

impl MicrophoneInput {
    /// Only the first command counts: the thread ends with it.
    pub(super) fn send(&mut self, command: Command) {
        if let Some(commands) = self.commands.take() {
            // The thread has ended already, which its events told.
            commands.send(command).ok();
        }
    }
}

/// The inputs there are and the one the system picks. Neither Linux nor Windows asks the app
/// for the microphone, so the permission is unknown, which doesn't grey the mic.
pub fn probe() -> Result<Inventory> {
    let host = cpal::default_host();
    let microphones = host
        .input_devices()
        .context("listing the microphones")?
        .filter_map(|device| {
            Some(InputDeviceInfo {
                uid: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_string(),
            })
        })
        .collect();
    let automatic_microphone = host
        .default_input_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    Ok(Inventory {
        microphones,
        automatic_microphone,
        microphone_permission: PermissionStatus::Unknown,
    })
}

/// Records from `microphone` (a cpal device id, `None` for the system's input) on a thread of
/// its own until it's stopped.
pub fn record(
    microphone: Option<String>,
    events: UnboundedSender<SourceEvent>,
) -> Result<MicrophoneInput> {
    let (commands, received) = mpsc::channel();
    thread::Builder::new()
        .name("dictation microphone".into())
        .spawn(move || {
            events
                .unbounded_send(SourceEvent::Languages(sys_locale::get_locales().collect()))
                .ok();
            if let Err(error) = listen(microphone.as_deref(), &events, received) {
                log::info!("dictation couldn't record: {error:#}");
                events
                    .unbounded_send(SourceEvent::Error {
                        code: ErrorCode::MicrophoneFailed,
                        message: format!("{error:#}"),
                    })
                    .ok();
            }
        })
        .context("starting the microphone's thread")?;
    Ok(MicrophoneInput {
        commands: Some(commands),
    })
}

/// What the stream's callback hands the thread.
enum Captured {
    /// 16 kHz mono samples.
    Audio(Vec<f32>),
    Failed(String),
}

fn listen(
    microphone: Option<&str>,
    events: &UnboundedSender<SourceEvent>,
    commands: Receiver<Command>,
) -> Result<()> {
    let device = input_device(microphone)?;
    let config = device
        .default_input_config()
        .context("reading the microphone's format")?;
    let (captured, heard) = mpsc::channel();
    let stream = open_stream(&device, &config, captured)?;
    stream.play().context("starting the microphone")?;
    events.unbounded_send(SourceEvent::Recording).ok();
    loop {
        match commands.recv_timeout(BATCH) {
            Ok(Command::Stop) => {
                drop(stream);
                // What the callback sent before the stream closed still counts.
                send_heard(&heard, events)?;
                events.unbounded_send(SourceEvent::Stopped).ok();
                return Ok(());
            }
            // Cancelled, or the composer let go of the recording.
            Ok(Command::Cancel) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => send_heard(&heard, events)?,
        }
    }
}

/// The chosen input, or the system's when it's gone or none was chosen.
fn input_device(microphone: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(uid) = microphone {
        let chosen = cpal::DeviceId::from_str(uid)
            .ok()
            .and_then(|id| host.device_by_id(&id));
        match chosen {
            Some(device) => return Ok(device),
            None => log::info!("the chosen microphone {uid} is gone, so the system's is used"),
        }
    }
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow!("No microphone was found."))?;
    // cpal's virtual default device on Windows can fail to open (Zed's `resolve_device`): the
    // endpoint it stands for opens.
    #[cfg(target_os = "windows")]
    let device = host
        .device_by_id(&device.id().context("naming the system's microphone")?)
        .context("the system's microphone is gone")?;
    Ok(device)
}

/// Sends what the callback heard since the last batch, with its loudness.
fn send_heard(heard: &Receiver<Captured>, events: &UnboundedSender<SourceEvent>) -> Result<()> {
    let mut samples = Vec::new();
    let ended = loop {
        match heard.try_recv() {
            Ok(Captured::Audio(audio)) => samples.extend(audio),
            // What came before it still counts.
            Ok(Captured::Failed(message)) => break Err(anyhow!(message)),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => break Ok(()),
        }
    };
    if !samples.is_empty() {
        events
            .unbounded_send(SourceEvent::Level(level(&samples)))
            .ok();
        events.unbounded_send(SourceEvent::Audio(samples)).ok();
    }
    ended
}

/// Whether cpal's stream records on after telling of this. A machine busy with builds drops a
/// buffer now and then, which costs a few milliseconds of sound, not the dictation.
fn stream_goes_on(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
    )
}

/// The web recorder's loudness: the square root of the RMS, scaled so speech fills the bars.
pub(super) fn level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    let mean_square =
        samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    (mean_square.sqrt().sqrt() * 1.6).min(1.)
}

fn open_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    captured: Sender<Captured>,
) -> Result<cpal::Stream> {
    let format = config.sample_format();
    // Refused here, it says so; read as silence, it would say no speech was heard.
    anyhow::ensure!(
        !format.is_dsd(),
        "The microphone records in {format}, which can't be read."
    );
    let channels = usize::from(config.channels().max(1));
    let mut resampler = Resampler::new(f64::from(config.sample_rate()));
    let failed = captured.clone();
    let mut mono = Vec::new();
    device
        .build_input_stream_raw(
            config.config(),
            format,
            move |data, _: &_| {
                mono.clear();
                if !mix_to_mono(format, data, channels, &mut mono) {
                    return;
                }
                // The thread has stopped listening: nothing to do but drop it.
                captured.send(Captured::Audio(resampler.push(&mono))).ok();
            },
            move |error| {
                if stream_goes_on(error.kind()) {
                    log::debug!("the microphone goes on after: {error}");
                    return;
                }
                failed.send(Captured::Failed(error.to_string())).ok();
            },
            None,
        )
        .context("opening the microphone")
}

/// Averages each frame's channels into `mono`, as f32; false for a format it can't read.
fn mix_to_mono(
    format: SampleFormat,
    data: &cpal::Data,
    channels: usize,
    mono: &mut Vec<f32>,
) -> bool {
    fn mix<T: SizedSample>(data: &cpal::Data, channels: usize, mono: &mut Vec<f32>) -> bool
    where
        f32: cpal::FromSample<T>,
    {
        let Some(samples) = data.as_slice::<T>() else {
            return false;
        };
        mono.extend(samples.chunks(channels).map(|frame| {
            frame
                .iter()
                .map(|sample| sample.to_sample::<f32>())
                .sum::<f32>()
                / frame.len() as f32
        }));
        true
    }
    match format {
        SampleFormat::I8 => mix::<i8>(data, channels, mono),
        SampleFormat::I16 => mix::<i16>(data, channels, mono),
        SampleFormat::I24 => mix::<cpal::I24>(data, channels, mono),
        SampleFormat::I32 => mix::<i32>(data, channels, mono),
        SampleFormat::I64 => mix::<i64>(data, channels, mono),
        SampleFormat::U8 => mix::<u8>(data, channels, mono),
        SampleFormat::U16 => mix::<u16>(data, channels, mono),
        SampleFormat::U24 => mix::<cpal::U24>(data, channels, mono),
        SampleFormat::U32 => mix::<u32>(data, channels, mono),
        SampleFormat::U64 => mix::<u64>(data, channels, mono),
        SampleFormat::F32 => mix::<f32>(data, channels, mono),
        SampleFormat::F64 => mix::<f64>(data, channels, mono),
        _ => false,
    }
}

/// Linear resampling to 16 kHz, carrying the last sample and the position across blocks, as
/// the web recorder does.
pub(super) struct Resampler {
    step: f64,
    position: f64,
    previous: f32,
}

impl Resampler {
    pub(super) fn new(rate: f64) -> Self {
        Self {
            step: rate / TARGET_RATE,
            position: 0.,
            previous: 0.,
        }
    }

    pub(super) fn push(&mut self, input: &[f32]) -> Vec<f32> {
        let Some(&last) = input.last() else {
            return Vec::new();
        };
        let mut output = Vec::with_capacity((input.len() as f64 / self.step) as usize + 1);
        while self.position < input.len() as f64 {
            let index = self.position.floor() as usize;
            let fraction = (self.position - index as f64) as f32;
            let left = match index {
                0 => self.previous,
                _ => input[index - 1],
            };
            let right = input[index];
            output.push(left + (right - left) * fraction);
            self.position += self.step;
        }
        self.position -= input.len() as f64;
        self.previous = last;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dropped buffer doesn't end a dictation; a microphone that's gone does, with what was
    /// heard before it.
    #[test]
    fn a_glitch_goes_on_and_a_lost_microphone_keeps_what_it_heard() {
        assert!(stream_goes_on(ErrorKind::Xrun));
        assert!(!stream_goes_on(ErrorKind::DeviceNotAvailable));

        let (captured, heard) = mpsc::channel();
        captured.send(Captured::Audio(vec![0.5])).expect("open");
        captured
            .send(Captured::Failed("unplugged".into()))
            .expect("open");
        let (events, mut sent) = futures::channel::mpsc::unbounded();
        assert!(send_heard(&heard, &events).is_err());
        assert!(matches!(sent.try_recv(), Ok(SourceEvent::Level(_))));
        assert!(matches!(sent.try_recv(), Ok(SourceEvent::Audio(samples)) if samples == [0.5]));
    }
}
