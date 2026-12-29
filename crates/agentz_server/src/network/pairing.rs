//! Pairing and devices (round topics 3 D and 10): one-time codes and links good for ten
//! minutes, and `network/devices.json`, which keeps for each device let in only its token's
//! hash, its name, kind and when it was last seen. A device unused for 30 days must pair
//! again (t3code's rule).

use std::path::{Path, PathBuf};

use agentz_protocol::network::{
    DEVICE_UNUSED_LIMIT_MS, Device, DeviceId, DeviceKind, DeviceRoute, PAIRING_LIFETIME_MS,
    PairingOffer, pairing_link,
};
use anyhow::{Context as _, Result};
use base64::Engine as _;
use ring::rand::SecureRandom as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// Wrong codes in a row after which every open code is withdrawn, so six digits can't be
/// guessed in the ten minutes they last.
pub(crate) const MAX_WRONG_CODES: u32 = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StoredDevice {
    id: DeviceId,
    name: String,
    kind: DeviceKind,
    /// The SHA-256 of its token, in hex: the token itself is only the device's.
    token_hash: String,
    #[serde(default)]
    route: Option<DeviceRoute>,
    paired_at: u64,
    last_seen: u64,
}

/// The devices let in, as `devices.json` keeps them.
pub(crate) struct Devices {
    path: PathBuf,
    devices: Vec<StoredDevice>,
}

/// Why a device wasn't let in, as it's told.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    UnknownToken,
    Unused,
    WrongCode,
    TooManyWrongCodes,
}

impl Refusal {
    pub(crate) fn message(&self) -> String {
        match self {
            Refusal::UnknownToken => "This device isn't paired with the machine.".into(),
            Refusal::Unused => "This device wasn't used for 30 days. Pair it again.".into(),
            Refusal::WrongCode => "That code is wrong or has expired.".into(),
            Refusal::TooManyWrongCodes => {
                "Too many wrong codes. Make a new one and try again.".into()
            }
        }
    }
}

impl Devices {
    /// None yet, saved in `folder`, for when the file couldn't be read.
    pub(crate) fn empty(folder: &Path) -> Self {
        Self {
            path: folder.join("devices.json"),
            devices: Vec::new(),
        }
    }

    pub(crate) fn load(folder: &Path) -> Result<Self> {
        let path = folder.join("devices.json");
        let devices = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("parsing {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", path.display()));
            }
        };
        Ok(Self { path, devices })
    }

    fn save(&self) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.devices).context("encoding the devices")?;
        crate::network::write_private(&self.path, &bytes)
    }

    /// A new device, saved, and its token, which only it gets.
    pub(crate) fn add(
        &mut self,
        name: &str,
        kind: DeviceKind,
        now: u64,
    ) -> Result<(Device, String)> {
        let token = random_text(32)?;
        let stored = StoredDevice {
            id: DeviceId(hex(&random_bytes(8)?)),
            name: name.trim().chars().take(80).collect(),
            kind,
            token_hash: token_hash(&token),
            route: None,
            paired_at: now,
            last_seen: now,
        };
        let device = shown(&stored, false);
        self.devices.push(stored);
        self.save()?;
        Ok((device, token))
    }

    /// The device holding `token`. One unused for 30 days is removed and must pair again.
    pub(crate) fn authenticate(&mut self, token: &str, now: u64) -> Result<DeviceId, Refusal> {
        let hash = token_hash(token);
        let index = self
            .devices
            .iter()
            .position(|device| device.token_hash == hash)
            .ok_or(Refusal::UnknownToken)?;
        if is_unused(&self.devices[index], now) {
            self.devices.remove(index);
            self.save_logged();
            return Err(Refusal::Unused);
        }
        Ok(self.devices[index].id.clone())
    }

    /// Notes when and how a device was last there.
    pub(crate) fn seen(&mut self, id: &DeviceId, route: Option<DeviceRoute>, now: u64) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.id == *id) {
            device.last_seen = now;
            if route.is_some() {
                device.route = route;
            }
            self.save_logged();
        }
    }

    pub(crate) fn remove(&mut self, id: &DeviceId) -> bool {
        let count = self.devices.len();
        self.devices.retain(|device| device.id != *id);
        let removed = self.devices.len() != count;
        if removed {
            self.save_logged();
        }
        removed
    }

    pub(crate) fn contains(&self, id: &DeviceId) -> bool {
        self.devices.iter().any(|device| device.id == *id)
    }

    /// Drops the devices unused for 30 days, except those connected now.
    pub(crate) fn prune(&mut self, now: u64, connected: impl Fn(&DeviceId) -> bool) {
        let count = self.devices.len();
        self.devices
            .retain(|device| connected(&device.id) || !is_unused(device, now));
        if self.devices.len() != count {
            self.save_logged();
        }
    }

    /// The most recently seen first.
    pub(crate) fn list(&self, connected: impl Fn(&DeviceId) -> bool) -> Vec<Device> {
        let mut devices: Vec<Device> = self
            .devices
            .iter()
            .map(|device| shown(device, connected(&device.id)))
            .collect();
        devices.sort_by(|a, b| {
            (b.connected, b.last_seen, &a.name).cmp(&(a.connected, a.last_seen, &b.name))
        });
        devices
    }

    fn save_logged(&self) {
        if let Err(error) = self.save() {
            log::error!("failed to save the devices: {error:#}");
        }
    }

    #[cfg(test)]
    pub(crate) fn set_last_seen_for_test(&mut self, id: &DeviceId, last_seen: u64) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.id == *id) {
            device.last_seen = last_seen;
        }
    }
}

fn is_unused(device: &StoredDevice, now: u64) -> bool {
    now.saturating_sub(device.last_seen) > DEVICE_UNUSED_LIMIT_MS
}

fn shown(device: &StoredDevice, connected: bool) -> Device {
    Device {
        id: device.id.clone(),
        name: device.name.clone(),
        kind: device.kind,
        route: device.route,
        paired_at: device.paired_at,
        last_seen: device.last_seen,
        connected,
    }
}

/// The open codes and links. Kept in memory only: a restart withdraws them.
#[derive(Default)]
pub(crate) struct Offers {
    offers: Vec<PairingOffer>,
    next_id: u64,
    wrong_codes: u32,
}

impl Offers {
    pub(crate) fn create(&mut self, address: &str, now: u64) -> Result<PairingOffer> {
        self.next_id += 1;
        let secret = random_text(24)?;
        let number = u64::from_le_bytes(random_bytes(8)?.try_into().unwrap_or_default());
        let offer = PairingOffer {
            id: self.next_id,
            code: format!("{:06}", number % 1_000_000),
            link: pairing_link(address, &secret),
            secret,
            address: address.to_string(),
            only_here: None,
            expires_at: now + PAIRING_LIFETIME_MS,
        };
        self.offers.push(offer.clone());
        Ok(offer)
    }

    /// Uses up the offer whose code or secret was given. Too many wrong ones withdraw them
    /// all; the ids withdrawn are in the error's second half.
    pub(crate) fn redeem(&mut self, given: &str, now: u64) -> Result<u64, (Refusal, Vec<u64>)> {
        self.expire(now);
        // A code may be typed spaced or dashed ("482 913", "482-913"); a link's secret is
        // URL-safe base64, which has dashes of its own, so it's compared as given.
        let secret = given.trim();
        let code: String = given
            .chars()
            .filter(|character| !character.is_whitespace() && *character != '-')
            .collect();
        let found = self.offers.iter().position(|offer| {
            (!code.is_empty() && constant_time_eq(&offer.code, &code))
                || (!secret.is_empty() && constant_time_eq(&offer.secret, secret))
        });
        match found {
            Some(index) => {
                self.wrong_codes = 0;
                Ok(self.offers.remove(index).id)
            }
            None => {
                self.wrong_codes += 1;
                if self.wrong_codes >= MAX_WRONG_CODES {
                    self.wrong_codes = 0;
                    let withdrawn = self.offers.drain(..).map(|offer| offer.id).collect();
                    Err((Refusal::TooManyWrongCodes, withdrawn))
                } else {
                    Err((Refusal::WrongCode, Vec::new()))
                }
            }
        }
    }

    /// Drops the offers past their time, and returns their ids.
    pub(crate) fn expire(&mut self, now: u64) -> Vec<u64> {
        let (expired, open): (Vec<_>, Vec<_>) = std::mem::take(&mut self.offers)
            .into_iter()
            .partition(|offer| offer.expires_at <= now);
        self.offers = open;
        expired.into_iter().map(|offer| offer.id).collect()
    }

    pub(crate) fn cancel(&mut self, id: u64) -> bool {
        let count = self.offers.len();
        self.offers.retain(|offer| offer.id != id);
        self.offers.len() != count
    }

    pub(crate) fn is_open(&self, id: u64) -> bool {
        self.offers.iter().any(|offer| offer.id == id)
    }

    pub(crate) fn clear(&mut self) -> Vec<u64> {
        self.offers.drain(..).map(|offer| offer.id).collect()
    }
}

pub(super) fn token_hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

fn random_bytes(count: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; count];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("reading random bytes"))?;
    Ok(bytes)
}

/// Random bytes in URL-safe base64, for tokens and links.
pub(crate) fn random_text(count: usize) -> Result<String> {
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes(count)?))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    #[test]
    fn a_code_works_once() {
        let mut offers = Offers::default();
        let offer = offers.create("192.168.1.40:7400", NOW).expect("offer");
        assert_eq!(offer.code.len(), 6);
        assert_eq!(
            offer.link,
            format!(
                "https://agent.1lc.uz/pair#192.168.1.40:7400/{}",
                offer.secret
            )
        );
        assert_eq!(offers.redeem(&offer.spaced_code(), NOW + 1), Ok(offer.id));
        assert_eq!(
            offers.redeem(&offer.code, NOW + 2),
            Err((Refusal::WrongCode, Vec::new()))
        );
    }

    #[test]
    fn a_link_secret_works_as_the_code() {
        let mut offers = Offers::default();
        let offer = offers.create("devbox1:7400", NOW).expect("offer");
        assert_eq!(offers.redeem(&offer.secret, NOW), Ok(offer.id));
    }

    #[test]
    fn a_secret_with_dashes_works() {
        let mut offers = Offers::default();
        let mut offer = offers.create("devbox1:7400", NOW).expect("offer");
        // URL-safe base64 has dashes, which a typed code's are taken out of.
        offer.secret = "ab-cd_ef-gh".to_string();
        offers.offers[0].secret = offer.secret.clone();
        assert_eq!(offers.redeem(&offer.secret, NOW), Ok(offer.id));
    }

    #[test]
    fn codes_expire_after_ten_minutes() {
        let mut offers = Offers::default();
        let offer = offers.create("devbox1:7400", NOW).expect("offer");
        assert_eq!(
            offers.redeem(&offer.code, NOW + PAIRING_LIFETIME_MS),
            Err((Refusal::WrongCode, Vec::new()))
        );
        assert!(!offers.is_open(offer.id));
    }

    #[test]
    fn wrong_codes_withdraw_every_code() {
        let mut offers = Offers::default();
        let offer = offers.create("devbox1:7400", NOW).expect("offer");
        let wrong = if offer.code == "000000" {
            "000001"
        } else {
            "000000"
        };
        for _ in 1..MAX_WRONG_CODES {
            assert_eq!(
                offers.redeem(wrong, NOW),
                Err((Refusal::WrongCode, Vec::new()))
            );
        }
        assert_eq!(
            offers.redeem(wrong, NOW),
            Err((Refusal::TooManyWrongCodes, vec![offer.id]))
        );
        assert!(offers.redeem(&offer.code, NOW).is_err());
    }

    #[test]
    fn devices_keep_only_token_hashes_and_expire_unused() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let mut devices = Devices::load(folder.path()).expect("empty");
        let (device, token) = devices
            .add("Safari on iPhone", DeviceKind::Browser, NOW)
            .expect("added");
        let saved = std::fs::read_to_string(folder.path().join("devices.json")).expect("saved");
        assert!(!saved.contains(&token));
        assert!(saved.contains(&token_hash(&token)));

        let mut devices = Devices::load(folder.path()).expect("loaded");
        assert_eq!(devices.authenticate(&token, NOW + 1), Ok(device.id.clone()));
        assert_eq!(
            devices.authenticate("another", NOW + 1),
            Err(Refusal::UnknownToken)
        );
        devices.seen(&device.id, Some(DeviceRoute::Tailscale), NOW + 5);
        assert_eq!(
            devices.list(|_| false)[0].route,
            Some(DeviceRoute::Tailscale)
        );
        assert_eq!(
            devices.authenticate(&token, NOW + 5 + DEVICE_UNUSED_LIMIT_MS + 1),
            Err(Refusal::Unused)
        );
        assert!(!devices.contains(&device.id));
        assert!(
            Devices::load(folder.path())
                .expect("loaded")
                .list(|_| false)
                .is_empty()
        );
    }
}
