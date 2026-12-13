//! The copies of a picture shown behind the app's window (`design/appearance`): the picture
//! turned as its camera says and scaled down to what a window shows, and once more small and
//! blurred for Soften picture, kept in the data directory's `backgrounds`, where the server's
//! pages show it too. The desktop app makes them from a file on its Mac; a machine's server
//! makes them for a browser (`agentz_protocol::browser_files`), which has no folders.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder as _, ImageReader};

/// The copy's longest side: a full-screen window on a 4K display. Larger pictures only cost
/// memory, since the window draws the copy whole.
pub const PICTURE_SIZE: u32 = 3840;
/// The softened copy's longest side. It's blurred, so the window scaling it up doesn't show.
pub const SOFT_PICTURE_SIZE: u32 = 1280;
/// The blur's radius at that size: about what the board's mock showed.
const SOFT_PICTURE_BLUR: f32 = 28.;
const JPEG_QUALITY: u8 = 90;
/// What the copies a browser had made are named with, so the desktop app sharing the folder
/// leaves them be.
pub const BROWSER_PREFIX: &str = "web-";

/// The `backgrounds` folder in a data directory.
pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("backgrounds")
}

/// The copy's file name, sharp or softened.
pub fn file_name(name: &str, soften: bool) -> String {
    if soften {
        format!("{name}-soft.jpg")
    } else {
        format!("{name}.jpg")
    }
}

/// The copy of the picture named `name` in `directory`, sharp or softened.
pub fn picture_path(directory: &Path, name: &str, soften: bool) -> PathBuf {
    directory.join(file_name(name, soften))
}

/// Copies the picture at `source` into `directory`, both copies. Returns their name, new for
/// each picture and starting with `prefix`, so an image cache never shows an old one. Slow and
/// blocking; run it in the background.
pub fn import(source: &Path, directory: &Path, prefix: &str) -> Result<String> {
    let picture = match read_picture(source) {
        Ok(picture) => picture,
        #[cfg(target_os = "macos")]
        Err(error) => read_with_sips(source).map_err(|sips_error| {
            log::info!("sips couldn't convert {}: {sips_error:#}", source.display());
            error
        })?,
        #[cfg(not(target_os = "macos"))]
        Err(error) => return Err(error),
    };

    let sharp = scaled_down(picture, PICTURE_SIZE, FilterType::CatmullRom);
    let soft = scaled_down(sharp.clone(), SOFT_PICTURE_SIZE, FilterType::Triangle)
        .fast_blur(SOFT_PICTURE_BLUR);

    let name = format!(
        "{prefix}{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
    );
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    write_jpeg(&sharp, &picture_path(directory, &name, false))?;
    write_jpeg(&soft, &picture_path(directory, &name, true))?;
    Ok(name)
}

/// [`import`] for a picture given as its bytes: kept in a file of its own meanwhile, which
/// macOS's `sips` needs for the pictures `image` can't read.
pub fn import_bytes(bytes: &[u8], directory: &Path, prefix: &str) -> Result<String> {
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    let source = directory.join(format!(
        ".importing-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::write(&source, bytes).with_context(|| format!("writing {}", source.display()))?;
    let imported = import(&source, directory, prefix);
    if let Err(error) = std::fs::remove_file(&source) {
        log::warn!("couldn't remove {}: {error}", source.display());
    }
    imported
}

/// The picture at `path`, turned as its camera says.
fn read_picture(path: &Path) -> Result<DynamicImage> {
    let mut decoder = ImageReader::open(path)
        .with_context(|| format!("opening {}", path.display()))?
        .with_guessed_format()
        .with_context(|| format!("reading {}", path.display()))?
        .into_decoder()
        .context("it isn't a picture agentZ can read (PNG, JPEG, WebP, GIF, TIFF or BMP)")?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder).context("decoding the picture")?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// macOS's own pictures, its wallpapers and an iPhone's photos, are HEIC, which `image` can't
/// read. `sips`, which comes with macOS, converts them to a JPEG, keeping how they're turned.
#[cfg(target_os = "macos")]
#[allow(
    clippy::disallowed_methods,
    reason = "importing blocks by design: the app and the server run it on a blocking thread"
)]
fn read_with_sips(source: &Path) -> Result<DynamicImage> {
    let converted = std::env::temp_dir().join(format!(
        "agentz-picture-{}-{}.jpg",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    // Its errors go in a file: a pipe's end, inherited by a process started meanwhile (an
    // `ssh`), can keep the output open long after sips exits (see `child_process`).
    let errors = converted.with_extension("log");
    let status = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "best"])
        .arg(source)
        .arg("--out")
        .arg(&converted)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(&errors).context("creating sips's log")?)
        .status()
        .context("running sips");
    let picture = match status {
        Ok(status) if status.success() => read_picture(&converted),
        Ok(status) => Err(anyhow::anyhow!(
            "sips failed ({status}): {}",
            std::fs::read_to_string(&errors).unwrap_or_default().trim()
        )),
        Err(error) => Err(error),
    };
    for file in [&converted, &errors] {
        if file.exists()
            && let Err(error) = std::fs::remove_file(file)
        {
            log::warn!("couldn't remove {}: {error}", file.display());
        }
    }
    picture
}

fn scaled_down(picture: DynamicImage, longest_side: u32, filter: FilterType) -> DynamicImage {
    if picture.width().max(picture.height()) <= longest_side {
        picture
    } else {
        picture.resize(longest_side, longest_side, filter)
    }
}

fn write_jpeg(picture: &DynamicImage, path: &Path) -> Result<()> {
    let file =
        std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    JpegEncoder::new_with_quality(std::io::BufWriter::new(file), JPEG_QUALITY)
        .encode_image(&picture.to_rgb8())
        .with_context(|| format!("writing {}", path.display()))
}

/// Deletes the desktop app's copies of every picture but `keep`'s. Browsers' copies are
/// theirs to delete ([`remove`]).
pub fn remove_others(directory: &Path, keep: Option<&str>) -> Result<()> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", directory.display()));
        }
    };
    for entry in entries {
        let path = entry?.path();
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let name = stem.trim_end_matches("-soft");
        if name.starts_with(BROWSER_PREFIX) || name.starts_with('.') {
            continue;
        }
        if keep != Some(name) {
            std::fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))?;
        }
    }
    Ok(())
}

/// Deletes both copies of the picture named `name`, if it's a plain name.
pub fn remove(directory: &Path, name: &str) -> Result<()> {
    anyhow::ensure!(is_plain_name(name), "{name:?} isn't a picture's name");
    for soften in [false, true] {
        let path = picture_path(directory, name, soften);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("deleting {}", path.display()));
            }
        }
    }
    Ok(())
}

/// A name that's only a file's, so it can't reach outside the folder.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture larger than a window is copied scaled down, once sharp and once small for
    /// Soften picture, and choosing another deletes the first one's copies, but not a
    /// browser's.
    #[test]
    fn pictures_are_copied_scaled_down() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let source = directory.path().join("wide.png");
        image::RgbImage::from_fn(5000, 1000, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        })
        .save(&source)
        .expect("the picture saves");
        let pictures = directory.path().join("backgrounds");

        let first = import(&source, &pictures, "").expect("the picture is copied");
        let sharp = image::open(picture_path(&pictures, &first, false)).expect("a sharp copy");
        assert_eq!((sharp.width(), sharp.height()), (PICTURE_SIZE, 768));
        let soft = image::open(picture_path(&pictures, &first, true)).expect("a soft copy");
        assert_eq!(soft.width(), SOFT_PICTURE_SIZE);

        let bytes = std::fs::read(&source).expect("the picture reads");
        let browsers =
            import_bytes(&bytes, &pictures, BROWSER_PREFIX).expect("the picture is copied");
        assert!(browsers.starts_with(BROWSER_PREFIX));

        std::thread::sleep(std::time::Duration::from_millis(2));
        let second = import(&source, &pictures, "").expect("the picture is copied");
        assert_ne!(first, second);
        remove_others(&pictures, Some(&second)).expect("the old copies are deleted");
        assert!(!picture_path(&pictures, &first, false).exists());
        assert!(!picture_path(&pictures, &first, true).exists());
        assert!(picture_path(&pictures, &second, false).exists());
        assert!(picture_path(&pictures, &second, true).exists());
        assert!(picture_path(&pictures, &browsers, true).exists());

        remove(&pictures, &browsers).expect("the browser's copies are deleted");
        assert!(!picture_path(&pictures, &browsers, false).exists());
        assert!(remove(&pictures, "../x").is_err());

        let text = directory.path().join("notes.txt");
        std::fs::write(&text, "not a picture").expect("the file saves");
        assert!(import(&text, &pictures, "").is_err());
        assert!(import_bytes(b"not a picture", &pictures, BROWSER_PREFIX).is_err());
        let left: Vec<_> = std::fs::read_dir(&pictures)
            .expect("the folder reads")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(left.is_empty(), "the picture's bytes are removed");
    }
}
