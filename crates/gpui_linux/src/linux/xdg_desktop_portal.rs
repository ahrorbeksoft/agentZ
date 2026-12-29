//! Provides a [calloop] event source from [XDG Desktop Portal] events
//!
//! This module uses the [ashpd] crate

use ashpd::desktop::settings::{ColorScheme, Settings};
use ashpd::zvariant::Value;
use calloop::channel::{Channel, Sender};
use calloop::{EventSource, Poll, PostAction, Readiness, Token, TokenFactory};
use futures::future::BoxFuture;
use smol::stream::StreamExt;

use gpui::{BackgroundExecutor, Task, WindowAppearance};

pub enum Event {
    WindowAppearance(WindowAppearance),
    #[cfg_attr(feature = "x11", allow(dead_code))]
    CursorTheme(String),
    #[cfg_attr(feature = "x11", allow(dead_code))]
    CursorSize(u32),
    ButtonLayout(String),
    #[cfg_attr(feature = "x11", allow(dead_code))]
    TextScaleFactor(f32),
    ReduceMotion(bool),
}

/// Forwards desktop settings from the portal to the event loop.
///
/// Owns the task that listens to the portal, so removing the source from the loop cancels it and
/// releases its D-Bus subscriptions.
pub struct XDPEventSource {
    channel: Channel<Event>,
    _listener: Task<()>,
}

impl XDPEventSource {
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let (sender, channel) = calloop::channel::channel();
        let listener = executor.spawn(async move {
            if let Err(error) = listen(sender).await {
                log::debug!("stopped listening to desktop portal settings: {error:#}");
            }
        });
        Self {
            channel,
            _listener: listener,
        }
    }
}

async fn listen(sender: Sender<Event>) -> anyhow::Result<()> {
    let settings = Settings::new().await?;

    if let Ok(initial_appearance) = settings.color_scheme().await {
        sender.send(Event::WindowAppearance(
            window_appearance_from_color_scheme(initial_appearance),
        ))?;
    }
    if let Ok(initial_theme) = settings
        .read::<String>("org.gnome.desktop.interface", "cursor-theme")
        .await
    {
        sender.send(Event::CursorTheme(initial_theme))?;
    }

    // If u32 is used here, it throws invalid type error
    if let Ok(initial_size) = settings
        .read::<i32>("org.gnome.desktop.interface", "cursor-size")
        .await
    {
        sender.send(Event::CursorSize(initial_size as u32))?;
    }

    if let Ok(initial_layout) = settings
        .read::<String>("org.gnome.desktop.wm.preferences", "button-layout")
        .await
    {
        sender.send(Event::ButtonLayout(initial_layout))?;
    }

    if let Ok(initial_scale) = settings
        .read::<f64>("org.gnome.desktop.interface", "text-scaling-factor")
        .await
    {
        if let Some(scale) = text_scale_factor(initial_scale) {
            sender.send(Event::TextScaleFactor(scale))?;
        }
    }

    let motion = MotionSettings::read(&settings).await;
    if let Some(reduce_motion) = motion.reduce_motion() {
        sender.send(Event::ReduceMotion(reduce_motion))?;
    }

    // Each listener runs until its stream or the channel closes. They're joined rather than
    // spawned, so that cancelling this future cancels them all.
    let mut listeners: Vec<BoxFuture<'_, anyhow::Result<()>>> = Vec::new();

    if let Ok(mut cursor_theme_changed) = settings
        .receive_setting_changed_with_args("org.gnome.desktop.interface", "cursor-theme")
        .await
    {
        let sender = sender.clone();
        listeners.push(Box::pin(async move {
            while let Some(theme) = cursor_theme_changed.next().await {
                sender.send(Event::CursorTheme(theme?))?;
            }
            anyhow::Ok(())
        }));
    }

    if let Ok(mut cursor_size_changed) = settings
        .receive_setting_changed_with_args::<i32>("org.gnome.desktop.interface", "cursor-size")
        .await
    {
        let sender = sender.clone();
        listeners.push(Box::pin(async move {
            while let Some(size) = cursor_size_changed.next().await {
                sender.send(Event::CursorSize(size? as u32))?;
            }
            anyhow::Ok(())
        }));
    }

    if let Ok(mut button_layout_changed) = settings
        .receive_setting_changed_with_args("org.gnome.desktop.wm.preferences", "button-layout")
        .await
    {
        let sender = sender.clone();
        listeners.push(Box::pin(async move {
            while let Some(layout) = button_layout_changed.next().await {
                sender.send(Event::ButtonLayout(layout?))?;
            }
            anyhow::Ok(())
        }));
    }

    if let Ok(mut text_scale_changed) = settings
        .receive_setting_changed_with_args::<f64>(
            "org.gnome.desktop.interface",
            "text-scaling-factor",
        )
        .await
    {
        let sender = sender.clone();
        listeners.push(Box::pin(async move {
            while let Some(scale) = text_scale_changed.next().await {
                if let Some(scale) = text_scale_factor(scale?) {
                    sender.send(Event::TextScaleFactor(scale))?;
                }
            }
            anyhow::Ok(())
        }));
    }

    if let Ok(changes) = settings.receive_setting_changed().await {
        let sender = sender.clone();
        let mut changes = Box::pin(changes);
        let mut motion = motion;
        listeners.push(Box::pin(async move {
            while let Some(change) = changes.next().await {
                if motion.apply(change.namespace(), change.key(), change.value())
                    && let Some(reduce_motion) = motion.reduce_motion()
                {
                    sender.send(Event::ReduceMotion(reduce_motion))?;
                }
            }
            anyhow::Ok(())
        }));
    }

    let mut appearance_changed = settings.receive_color_scheme_changed().await?;
    listeners.push(Box::pin(async move {
        while let Some(scheme) = appearance_changed.next().await {
            sender.send(Event::WindowAppearance(
                window_appearance_from_color_scheme(scheme),
            ))?;
        }
        anyhow::Ok(())
    }));

    for result in futures::future::join_all(listeners).await {
        result?;
    }
    Ok(())
}

impl EventSource for XDPEventSource {
    type Event = Event;
    type Metadata = ();
    type Ret = ();
    type Error = anyhow::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        mut callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        self.channel.process_events(readiness, token, |evt, _| {
            if let calloop::channel::Event::Msg(msg) = evt {
                (callback)(msg, &mut ())
            }
        })?;

        Ok(PostAction::Continue)
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> calloop::Result<()> {
        self.channel.register(poll, token_factory)?;

        Ok(())
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> calloop::Result<()> {
        self.channel.reregister(poll, token_factory)?;

        Ok(())
    }

    fn unregister(&mut self, poll: &mut Poll) -> calloop::Result<()> {
        self.channel.unregister(poll)?;

        Ok(())
    }
}

const MIN_TEXT_SCALE_FACTOR: f32 = 0.5;
const MAX_TEXT_SCALE_FACTOR: f32 = 3.;

fn text_scale_factor(value: f64) -> Option<f32> {
    if !value.is_finite() || value <= 0. {
        return None;
    }
    Some((value as f32).clamp(MIN_TEXT_SCALE_FACTOR, MAX_TEXT_SCALE_FACTOR))
}

const APPEARANCE_NAMESPACE: &str = "org.freedesktop.appearance";
const REDUCED_MOTION_KEY: &str = "reduced-motion";
const GNOME_INTERFACE_NAMESPACE: &str = "org.gnome.desktop.interface";
const ENABLE_ANIMATIONS_KEY: &str = "enable-animations";

/// What the desktop says about motion: the portal's own setting, which newer desktops offer,
/// and GNOME's switch for its animations, which stands in for it elsewhere.
#[derive(Debug, Default)]
struct MotionSettings {
    /// 1 asks for reduced motion, 0 states no preference.
    reduced_motion: Option<u32>,
    enable_animations: Option<bool>,
}

impl MotionSettings {
    async fn read(settings: &Settings) -> Self {
        Self {
            reduced_motion: settings
                .read(APPEARANCE_NAMESPACE, REDUCED_MOTION_KEY)
                .await
                .ok(),
            enable_animations: settings
                .read(GNOME_INTERFACE_NAMESPACE, ENABLE_ANIMATIONS_KEY)
                .await
                .ok(),
        }
    }

    /// Takes a setting that changed; whether it was one of these.
    fn apply(&mut self, namespace: &str, key: &str, value: &Value<'_>) -> bool {
        match (namespace, key) {
            (APPEARANCE_NAMESPACE, REDUCED_MOTION_KEY) => {
                self.reduced_motion = value.downcast_ref().ok()
            }
            (GNOME_INTERFACE_NAMESPACE, ENABLE_ANIMATIONS_KEY) => {
                self.enable_animations = value.downcast_ref().ok()
            }
            _ => return false,
        }
        true
    }

    /// `None` on a desktop that has neither setting.
    fn reduce_motion(&self) -> Option<bool> {
        match self.reduced_motion {
            Some(reduced_motion) => Some(reduced_motion == 1),
            None => self.enable_animations.map(|enabled| !enabled),
        }
    }
}

fn window_appearance_from_color_scheme(cs: ColorScheme) -> WindowAppearance {
    match cs {
        ColorScheme::PreferDark => WindowAppearance::Dark,
        ColorScheme::PreferLight => WindowAppearance::Light,
        ColorScheme::NoPreference => WindowAppearance::Light,
    }
}

#[cfg(test)]
mod tests {
    use super::{MotionSettings, text_scale_factor};
    use ashpd::zvariant::Value;

    #[test]
    fn reduced_motion_is_the_portals_setting_or_else_gnomes_animations() {
        let mut settings = MotionSettings::default();
        assert_eq!(settings.reduce_motion(), None);

        let gnome = "org.gnome.desktop.interface";
        assert!(settings.apply(gnome, "enable-animations", &Value::from(false)));
        assert_eq!(settings.reduce_motion(), Some(true));
        assert!(settings.apply(gnome, "enable-animations", &Value::from(true)));
        assert_eq!(settings.reduce_motion(), Some(false));

        let portal = "org.freedesktop.appearance";
        assert!(settings.apply(portal, "reduced-motion", &Value::from(1u32)));
        assert_eq!(settings.reduce_motion(), Some(true));
        assert!(settings.apply(portal, "reduced-motion", &Value::from(0u32)));
        assert_eq!(settings.reduce_motion(), Some(false));
        assert!(settings.apply(gnome, "enable-animations", &Value::from(false)));
        assert_eq!(
            settings.reduce_motion(),
            Some(false),
            "the portal's own setting comes first"
        );

        assert!(!settings.apply(portal, "color-scheme", &Value::from(1u32)));
    }

    #[test]
    fn text_scale_factor_is_clamped_to_a_usable_range() {
        assert_eq!(text_scale_factor(1.0), Some(1.0));
        assert_eq!(text_scale_factor(1.25), Some(1.25));
        assert_eq!(text_scale_factor(2.0), Some(2.0));
        assert_eq!(text_scale_factor(0.1), Some(0.5), "clamped up");
        assert_eq!(text_scale_factor(10.0), Some(3.0), "clamped down");
        assert_eq!(text_scale_factor(0.0), None, "not a factor");
        assert_eq!(text_scale_factor(-1.0), None);
        assert_eq!(text_scale_factor(f64::NAN), None);
        assert_eq!(text_scale_factor(f64::INFINITY), None);
    }
}
