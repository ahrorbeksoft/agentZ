//! The picture behind the web app's window: a browser has no folders, so its first machine's
//! server copies the picture the user picks on the browser's device
//! ([`BrowserFilesRequest::ImportBackground`]) into its `backgrounds`, where its pages show it
//! too, and the window fetches the copy it shows from there.

use std::sync::Arc;

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use gpui::{App, Asset, ImageFormat, ImageSource};

use crate::app_settings::{AppSettingsStore, WindowBackground};
use crate::attachment_image::LoadFailure;
use crate::machines::Machines;

/// One of a picture's copies on the server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ServerPicture {
    pub name: String,
    pub soften: bool,
}

/// Fetches a copy from the browser's first machine and decodes it.
pub(super) enum ServerPictureLoader {}

impl Asset for ServerPictureLoader {
    type Source = ServerPicture;
    type Output = Result<Arc<gpui::RenderImage>, LoadFailure>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let client = Machines::local(cx);
        let while_offline = !client.read(cx).is_online();
        let response = client.read(cx).request(Request::BrowserFiles(
            BrowserFilesRequest::BackgroundPicture {
                name: source.name.clone(),
                soften: source.soften,
            },
        ));
        let svg_renderer = cx.svg_renderer();
        async move {
            let image = async {
                let Response::BrowserFiles(BrowserFilesResponse::Data(data)) = response.await?
                else {
                    return Err(anyhow!("the machine sent something else"));
                };
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .context("decoding the picture's base64")?;
                gpui::Image::from_bytes(ImageFormat::Jpeg, bytes).to_image_data(svg_renderer)
            }
            .await;
            image.map_err(|error| {
                log::error!("failed to load the picture {}: {error:#}", source.name);
                LoadFailure {
                    error: error.into(),
                    while_offline,
                }
            })
        }
    }
}

/// The copy as an image the window draws, fetched once and kept.
pub(super) fn image_source(picture: ServerPicture) -> ImageSource {
    ImageSource::Custom(Arc::new(move |window, cx| {
        match window.use_asset::<ServerPictureLoader>(&picture, cx)? {
            Ok(image) => Some(Ok(image)),
            Err(failure) => {
                // Asked for while the machine was offline: asked for again once it's back.
                if failure.while_offline && Machines::local(cx).read(cx).is_online() {
                    cx.remove_asset::<ServerPictureLoader>(&picture);
                }
                Some(Err(failure.error))
            }
        }
    }))
}

/// Shows `bytes`, a picture picked on the browser's device, behind the window: copied by the
/// first machine's server, after which the picture shown before is deleted there.
pub(super) fn choose_picture(bytes: Vec<u8>, cx: &mut App) -> gpui::Task<Result<()>> {
    let app_settings = AppSettingsStore::global(cx);
    let client = Machines::local(cx);
    let imported = client.read(cx).request(Request::BrowserFiles(
        BrowserFilesRequest::ImportBackground {
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        },
    ));
    cx.spawn(async move |cx| {
        let name = match imported.await? {
            Response::BrowserFiles(BrowserFilesResponse::Picture(name)) => name,
            response => return Err(anyhow!("unexpected response: {response:?}")),
        };
        let previous = app_settings.update(cx, |store, cx| {
            let previous = store.settings().background_picture.clone();
            store.update(
                |settings| {
                    settings.window_background = WindowBackground::Picture;
                    settings.background_picture = Some(name.clone());
                },
                cx,
            );
            previous
        });
        if let Some(previous) = previous.filter(|previous| *previous != name) {
            let forgotten = cx.update(|cx| {
                for soften in [false, true] {
                    cx.remove_asset::<ServerPictureLoader>(&ServerPicture {
                        name: previous.clone(),
                        soften,
                    });
                }
                client.read(cx).request(Request::BrowserFiles(
                    BrowserFilesRequest::ForgetBackground { name: previous },
                ))
            });
            if let Err(error) = forgotten.await {
                log::warn!("couldn't delete the picture shown before: {error:#}");
            }
        }
        Ok(())
    })
}
