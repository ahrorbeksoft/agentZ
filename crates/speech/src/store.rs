//! The model files on this Mac: each downloaded only once the user picks a pack that needs it,
//! checked against the SHA-256 pinned in [`crate::packs`], unzipped beside, and moved into place
//! whole, so a file that's there is always a good one. Telegram downloads them from its own
//! servers (`DictationModels`); agentZ takes them from tinyasr's repository at the pinned commit.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use async_compression::futures::bufread::GzipDecoder;
use futures::io::BufReader;
use futures::{AsyncReadExt as _, AsyncWriteExt as _};
use http_client::{AsyncBody, HttpClient};
use sha2::{Digest as _, Sha256};

use crate::packs::ModelFile;

/// A folder of unzipped model files.
#[derive(Clone, Debug)]
pub struct ModelStore {
    dir: PathBuf,
}

impl ModelStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where `file` is once installed: its name without `.gz`.
    pub fn path(&self, file: &ModelFile) -> PathBuf {
        self.dir.join(file.installed_name())
    }

    pub fn is_installed(&self, file: &ModelFile) -> bool {
        self.path(file).is_file()
    }

    /// Downloads `file` from `client`, checks it, and unzips it into place. `progress` gets the
    /// bytes downloaded so far and the download's size. Dropping the future leaves nothing
    /// behind: the partial files are temporary ones.
    pub async fn install(
        &self,
        client: &dyn HttpClient,
        file: &ModelFile,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<()> {
        async_fs::create_dir_all(&self.dir)
            .await
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let url = file.url();
        log::info!("downloading {url}");
        let mut response = client
            .get(&url, AsyncBody::default(), true)
            .await
            .with_context(|| format!("downloading {url}"))?;
        ensure!(
            response.status().is_success(),
            "the server answered {}",
            response.status()
        );

        let download = tempfile::Builder::new()
            .prefix(".download-")
            .tempfile_in(&self.dir)
            .context("creating a file for the download")?;
        let mut writer = async_fs::File::from(download.reopen()?);
        let mut hasher = Sha256::new();
        let mut read = 0;
        let mut buffer = vec![0; 64 * 1024];
        let body = response.body_mut();
        loop {
            let count = body
                .read(&mut buffer)
                .await
                .context("the download stopped")?;
            if count == 0 {
                break;
            }
            hasher.update(&buffer[..count]);
            writer.write_all(&buffer[..count]).await?;
            read += count as u64;
            progress(read, file.size.max(read));
        }
        writer.flush().await?;
        drop(writer);
        let digest = format!("{:x}", hasher.finalize());
        ensure!(
            digest.eq_ignore_ascii_case(file.sha256),
            "the download doesn't match its checksum"
        );

        let unpacked = tempfile::Builder::new()
            .prefix(".unpack-")
            .tempfile_in(&self.dir)
            .context("creating a file to unzip into")?;
        let source = async_fs::File::open(download.path()).await?;
        let mut decoder = GzipDecoder::new(BufReader::new(source));
        let mut out = async_fs::File::from(unpacked.reopen()?);
        futures::io::copy(&mut decoder, &mut out)
            .await
            .context("unzipping the download")?;
        out.flush().await?;
        // On disk before it's in place, or a power cut could leave an empty file there.
        out.sync_all().await.context("saving the model")?;
        drop(out);
        let path = self.path(file);
        unpacked
            .persist(&path)
            .with_context(|| format!("moving the model to {}", path.display()))?;
        log::info!("installed {}", path.display());
        Ok(())
    }

    /// Deletes `file`; nothing when it isn't there.
    pub async fn remove(&self, file: &ModelFile) -> Result<()> {
        let path = self.path(file);
        match async_fs::remove_file(&path).await {
            Ok(()) => {
                log::info!("removed {}", path.display());
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use http_client::{FakeHttpClient, Response};

    use super::*;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        smol::block_on(async {
            let mut encoder = async_compression::futures::write::GzipEncoder::new(Vec::<u8>::new());
            encoder.write_all(bytes).await.unwrap_or_default();
            encoder.close().await.unwrap_or_default();
            encoder.into_inner()
        })
    }

    /// A model file whose download is `body`, checked against `body`'s own digest unless
    /// `sha256` is given.
    fn model_file(body: &[u8], sha256: Option<&str>) -> ModelFile {
        let digest = sha256.map_or_else(|| format!("{:x}", Sha256::digest(body)), str::to_string);
        ModelFile {
            name: "xx-yy.tzf.gz",
            size: body.len() as u64,
            sha256: Box::leak(digest.into_boxed_str()),
        }
    }

    /// Serves `body` for the model's URL and counts the requests.
    fn serving(
        body: Vec<u8>,
        status: u16,
    ) -> (Arc<http_client::HttpClientWithUrl>, Arc<AtomicUsize>) {
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = requests.clone();
        let client = FakeHttpClient::create(move |request| {
            counted.fetch_add(1, Ordering::SeqCst);
            let body = body.clone();
            async move {
                assert!(
                    request.uri().to_string().ends_with("/models/xx-yy.tzf.gz"),
                    "asked for {}",
                    request.uri()
                );
                Ok(Response::builder().status(status).body(body.into())?)
            }
        });
        (client, requests)
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn installs_a_verified_download_unzipped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path().join("models"));
        let body = gzip(b"TZF7 model bytes");
        let file = model_file(&body, None);
        let (client, requests) = serving(body.clone(), 200);
        let mut reports = Vec::new();
        smol::block_on(store.install(client.as_ref(), &file, |read, total| {
            reports.push((read, total))
        }))?;
        assert_eq!(std::fs::read(store.path(&file))?, b"TZF7 model bytes");
        assert!(store.is_installed(&file));
        assert_eq!(
            store.path(&file).file_name().unwrap_or_default(),
            "xx-yy.tzf"
        );
        assert_eq!(
            reports.last(),
            Some(&(body.len() as u64, body.len() as u64))
        );
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(leftovers(store.dir()), vec!["xx-yy.tzf".to_string()]);
        Ok(())
    }

    #[test]
    fn rejects_a_download_that_does_not_match_its_checksum() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path().to_path_buf());
        let body = gzip(b"tampered");
        let file = model_file(&body, Some(&"0".repeat(64)));
        let (client, _) = serving(body, 200);
        let error = smol::block_on(store.install(client.as_ref(), &file, |_, _| {}))
            .expect_err("a wrong checksum must fail");
        assert!(error.to_string().contains("checksum"), "{error:#}");
        assert!(!store.is_installed(&file));
        assert!(
            leftovers(store.dir()).is_empty(),
            "{:?}",
            leftovers(store.dir())
        );
        Ok(())
    }

    #[test]
    fn reports_a_failed_response_and_keeps_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path().to_path_buf());
        let file = model_file(b"", None);
        let (client, _) = serving(b"rate limited".to_vec(), 429);
        let error = smol::block_on(store.install(client.as_ref(), &file, |_, _| {}))
            .expect_err("a 429 must fail");
        assert!(error.to_string().contains("429"), "{error:#}");
        assert!(leftovers(store.dir()).is_empty());
        Ok(())
    }

    #[test]
    fn a_verified_download_that_is_not_gzip_is_not_installed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path().to_path_buf());
        let body = b"not gzipped".to_vec();
        let file = model_file(&body, None);
        let (client, _) = serving(body, 200);
        assert!(smol::block_on(store.install(client.as_ref(), &file, |_, _| {})).is_err());
        assert!(!store.is_installed(&file));
        assert!(leftovers(store.dir()).is_empty());
        Ok(())
    }

    #[test]
    fn removes_an_installed_file_and_ignores_a_missing_one() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path().to_path_buf());
        let file = model_file(b"", None);
        std::fs::File::create(store.path(&file))?.write_all(b"model")?;
        assert!(store.is_installed(&file));
        smol::block_on(store.remove(&file))?;
        assert!(!store.is_installed(&file));
        smol::block_on(store.remove(&file))?;
        Ok(())
    }
}
