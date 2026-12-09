//! The machine's local disks, as t3code's `parseLinuxMounts` and `parseDarwinMounts` find
//! them: storage file systems only, without system, boot, loop or read-only mounts, one entry
//! for the mounts of the same device (bind mounts, btrfs subvolumes, an APFS container's
//! volumes), with the one agentZ's data folder is on marked.

use std::path::Path;

/// t3code's `MAX_REPORTED_DISKS`.
pub(crate) const MAX_REPORTED_DISKS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveredMount {
    pub(crate) mount: String,
    pub(crate) label: Option<String>,
    pub(crate) is_agentz_storage: bool,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const LINUX_STORAGE_FS_TYPES: &[&str] = &[
    "ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "jfs", "reiserfs", "vfat", "exfat", "ntfs",
    "ntfs3", "fuseblk", "bcachefs", "apfs", "hfs", "hfsplus", "ufs", "nilfs2", "drvfs",
];

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const LINUX_IGNORED_MOUNT_PREFIXES: &[&str] = &[
    "/boot",
    "/efi",
    "/recovery",
    "/snap",
    "/dev",
    "/proc",
    "/sys",
    "/run",
    "/etc",
    "/usr",
    "/var/lib/docker",
    "/var/lib/containers",
    "/var/lib/kubelet",
    "/var/lib/snapd",
    "/var/snap",
];

/// mountinfo writes a space, tab, newline or backslash as `\` and three octal digits.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn unescape_mount_field(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && let Some(octal) = value.get(index + 1..index + 4)
            && let Ok(byte) = u8::from_str_radix(octal, 8)
        {
            out.push(byte);
            index += 4;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize(path: &str) -> &str {
    if path.len() > 1 {
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() { "/" } else { trimmed }
    } else {
        path
    }
}

fn path_contains(parent: &str, target: &str) -> bool {
    let base = normalize(parent);
    let child = normalize(target);
    base == "/"
        || child == base
        || child
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Of two mounts of the same device, the one to show: `/` first, then a mount of the device's
/// root, then the shortest path.
fn prefers(candidate: (&str, &str), current: (&str, &str)) -> bool {
    let ((candidate_mount, candidate_root), (current_mount, current_root)) = (candidate, current);
    if (candidate_mount == "/") != (current_mount == "/") {
        return candidate_mount == "/";
    }
    if (candidate_root == "/") != (current_root == "/") {
        return candidate_root == "/";
    }
    if candidate_mount.len() != current_mount.len() {
        return candidate_mount.len() < current_mount.len();
    }
    candidate_mount < current_mount
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct LinuxMount {
    mount: String,
    root: String,
    fs_type: String,
    source: String,
    read_only: bool,
    is_wsl_drive: bool,
    key: String,
}

/// Local storage mounts from Linux's `/proc/self/mountinfo`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn linux_mounts(mount_info: &str, storage_dir: &Path) -> Vec<DiscoveredMount> {
    let mut visible: Vec<LinuxMount> = Vec::new();
    for line in mount_info.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let Some(separator) = fields.iter().skip(6).position(|field| *field == "-") else {
            continue;
        };
        let separator = separator + 6;
        let field = |index: usize| fields.get(index).copied().unwrap_or_default();
        let major_minor = field(2);
        let root = unescape_mount_field(field(3));
        let mount = normalize(&unescape_mount_field(field(4))).to_string();
        if !mount.starts_with('/') {
            continue;
        }
        let fs_type = field(separator + 1).to_string();
        let source = unescape_mount_field(field(separator + 2));
        let super_options: Vec<&str> = field(separator + 3).split([',', ';']).collect();
        let is_wsl_drive = fs_type == "9p"
            && super_options.contains(&"aname=drvfs")
            && super_options.iter().any(|option| {
                option.strip_prefix("path=").is_some_and(|drive| {
                    let drive = drive.strip_suffix('\\').unwrap_or(drive);
                    drive.len() == 2
                        && drive.as_bytes()[0].is_ascii_alphabetic()
                        && drive.as_bytes()[1] == b':'
                })
            });
        let key = if !major_minor.is_empty() && (!major_minor.starts_with("0:") || fs_type == "9p")
        {
            format!("dev:{major_minor}")
        } else if source.starts_with("/dev/") {
            format!("src:{source}")
        } else {
            format!("mount:{mount}")
        };
        let entry = LinuxMount {
            read_only: field(5).split(',').any(|option| option == "ro"),
            mount,
            root,
            fs_type,
            source,
            is_wsl_drive,
            key,
        };
        // A later mount over the same point hides the earlier one.
        match visible
            .iter_mut()
            .find(|earlier| earlier.mount == entry.mount)
        {
            Some(earlier) => *earlier = entry,
            None => visible.push(entry),
        }
    }

    let storage_dir = storage_dir.to_string_lossy();
    let storage_key = visible
        .iter()
        .filter(|entry| path_contains(&entry.mount, &storage_dir))
        .max_by_key(|entry| entry.mount.len())
        .map(|entry| entry.key.clone());

    let mut kept: Vec<&LinuxMount> = Vec::new();
    for entry in &visible {
        if !LINUX_STORAGE_FS_TYPES.contains(&entry.fs_type.as_str()) && !entry.is_wsl_drive {
            continue;
        }
        if is_virtual_block_device(&entry.source) {
            continue;
        }
        if entry.read_only && entry.mount != "/" {
            continue;
        }
        let is_storage = storage_key.as_ref() == Some(&entry.key);
        if !is_storage
            && !path_contains("/run/media", &entry.mount)
            && LINUX_IGNORED_MOUNT_PREFIXES
                .iter()
                .any(|prefix| path_contains(prefix, &entry.mount))
        {
            continue;
        }
        match kept.iter_mut().find(|existing| existing.key == entry.key) {
            Some(existing) => {
                if prefers(
                    (&entry.mount, &entry.root),
                    (&existing.mount, &existing.root),
                ) {
                    *existing = entry;
                }
            }
            None => kept.push(entry),
        }
    }
    kept.into_iter()
        .map(|entry| DiscoveredMount {
            mount: entry.mount.clone(),
            label: None,
            is_agentz_storage: storage_key.as_ref() == Some(&entry.key),
        })
        .collect()
}

/// `/dev/loop0`, `/dev/zram0`, `/dev/ram0`, `/dev/sr0`: not storage.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_virtual_block_device(source: &str) -> bool {
    ["/dev/loop", "/dev/zram", "/dev/ram", "/dev/sr"]
        .iter()
        .any(|prefix| {
            source
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.chars().all(|character| character.is_ascii_digit()))
        })
}

/// A mounted file system, as macOS's `getfsstat` lists it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug)]
pub(crate) struct DarwinMount {
    pub(crate) device: String,
    pub(crate) mount: String,
    pub(crate) fs_type: String,
    pub(crate) local: bool,
    pub(crate) browsable: bool,
    pub(crate) read_only: bool,
}

/// One entry for an APFS container's volumes: they share its room.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn darwin_key(device: &str, fs_type: &str) -> String {
    if fs_type == "apfs"
        && let Some(rest) = device.strip_prefix("/dev/disk")
    {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with('s') {
            return format!("apfs:disk{digits}");
        }
    }
    device.to_string()
}

/// Local storage mounts on macOS: without hidden system and simulator volumes or read-only
/// disk images, and one for an APFS container's volumes.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn darwin_mounts(mounts: &[DarwinMount], storage_dir: &Path) -> Vec<DiscoveredMount> {
    let storage_dir = storage_dir.to_string_lossy();
    let keyed: Vec<(String, &DarwinMount)> = mounts
        .iter()
        .map(|mount| (darwin_key(&mount.device, &mount.fs_type), mount))
        .collect();
    let storage_key = keyed
        .iter()
        .filter(|(_, entry)| path_contains(&entry.mount, &storage_dir))
        .max_by_key(|(_, entry)| entry.mount.len())
        .map(|(key, _)| key.clone());
    let mut kept: Vec<(&String, &DarwinMount)> = Vec::new();
    for (key, entry) in &keyed {
        if !entry.device.starts_with("/dev/") || !entry.local || !entry.browsable {
            continue;
        }
        if entry.read_only && entry.mount != "/" {
            continue;
        }
        let is_storage = storage_key.as_ref() == Some(key);
        if entry.mount != "/" && !entry.mount.starts_with("/Volumes/") && !is_storage {
            continue;
        }
        match kept.iter_mut().find(|(existing, _)| *existing == key) {
            Some(existing) => {
                if prefers((&entry.mount, "/"), (&existing.1.mount, "/")) {
                    existing.1 = entry;
                }
            }
            None => kept.push((key, entry)),
        }
    }
    kept.into_iter()
        .map(|(key, entry)| DiscoveredMount {
            mount: entry.mount.clone(),
            label: entry
                .mount
                .strip_prefix("/Volumes/")
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string),
            is_agentz_storage: storage_key.as_ref() == Some(key),
        })
        .collect()
}

/// Sorted as t3code sorts them: agentZ's disk first, then the largest, then by mount.
pub(crate) fn sort_disks(disks: &mut [agentz_protocol::machine_load::MachineDisk]) {
    disks.sort_by(|left, right| {
        right
            .is_agentz_storage
            .cmp(&left.is_agentz_storage)
            .then(right.total_bytes.cmp(&left.total_bytes))
            .then_with(|| left.mount.cmp(&right.mount))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount(mount: &str, is_agentz_storage: bool) -> DiscoveredMount {
        DiscoveredMount {
            mount: mount.into(),
            label: None,
            is_agentz_storage,
        }
    }

    #[test]
    fn finds_linux_storage_without_pseudo_boot_or_loop_mounts_and_once_per_device() {
        let mount_info = [
            "34 48 0:30 / /run rw,nosuid - tmpfs tmpfs rw",
            "48 1 252:0 / / rw,relatime - ext4 /dev/mapper/ubuntu--vg-root rw",
            "54 48 259:2 / /boot rw,relatime - ext4 /dev/nvme0n1p2 rw",
            "60 48 7:0 / /snap/core/1 ro,nodev - squashfs /dev/loop0 ro",
            "62 48 8:16 / /mnt/readonly ro,relatime - ext4 /dev/sdb1 ro",
            "67 48 252:4 / /work rw,noatime - xfs /dev/mapper/ubuntu--vg-work rw",
            "395 48 252:4 /.agentz /home/theo/.agentz rw,noatime - xfs /dev/mapper/ubuntu--vg-work rw",
            "410 48 0:45 / /run/media/theo/My\\040Drive rw,relatime - exfat /dev/sdc1 rw",
            "420 48 0:51 /@ /mnt/btrfs rw,relatime - btrfs /dev/nvme1n1p1 rw",
            "421 48 0:52 /@home /mnt/btrfs/home rw,relatime - btrfs /dev/nvme1n1p1 rw",
            "430 48 0:60 / /tank/projects rw,noatime - zfs tank/projects rw",
            "440 48 0:70 / /mnt/c rw,noatime - 9p drvfs rw,aname=drvfs;path=C:\\;symlinkroot=/mnt/",
            "441 48 0:70 /Users /mnt/win-users rw,noatime - 9p drvfs rw,aname=drvfs;path=C:\\;symlinkroot=/mnt/",
        ]
        .join("\n");
        assert_eq!(
            linux_mounts(&mount_info, Path::new("/home/theo/.agentz")),
            vec![
                mount("/", false),
                mount("/work", true),
                mount("/run/media/theo/My Drive", false),
                mount("/mnt/btrfs", false),
                mount("/mnt/c", false),
            ]
        );
    }

    #[test]
    fn finds_macos_storage_once_per_apfs_container_without_hidden_or_network_volumes() {
        let entry = |device: &str, mount: &str, fs_type: &str, flags: &[&str]| DarwinMount {
            device: device.into(),
            mount: mount.into(),
            fs_type: fs_type.into(),
            local: flags.contains(&"local"),
            browsable: !flags.contains(&"nobrowse"),
            read_only: flags.contains(&"read-only"),
        };
        let mounts = [
            entry("/dev/disk3s1s1", "/", "apfs", &["local", "read-only"]),
            entry("devfs", "/dev", "devfs", &["local", "nobrowse"]),
            entry(
                "/dev/disk3s5",
                "/System/Volumes/Data",
                "apfs",
                &["local", "nobrowse"],
            ),
            entry("/dev/disk3s7", "/Volumes/SharedPool", "apfs", &["local"]),
            entry("/dev/disk5s1", "/Volumes/Samsung T7", "apfs", &["local"]),
            entry(
                "/dev/disk7s1",
                "/Volumes/Firefox",
                "apfs",
                &["local", "read-only"],
            ),
            entry("//user@nas/share", "/Volumes/NAS", "smbfs", &[]),
        ];
        assert_eq!(
            darwin_mounts(
                &mounts,
                Path::new("/System/Volumes/Data/Users/theo/.agentz")
            ),
            vec![mount("/", true), {
                DiscoveredMount {
                    label: Some("Samsung T7".into()),
                    ..mount("/Volumes/Samsung T7", false)
                }
            }]
        );
        // agentZ's folder on the external disk marks that one instead.
        let on_external = darwin_mounts(&mounts, Path::new("/Volumes/Samsung T7/agentz"));
        assert!(on_external[1].is_agentz_storage && !on_external[0].is_agentz_storage);
    }
}
