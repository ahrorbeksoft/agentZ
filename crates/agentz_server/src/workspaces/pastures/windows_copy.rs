//! Pastures on Windows (round topic 14 A in `design/windows/`): on a volume whose files can
//! share blocks (ReFS, which a Dev Drive is), each file is block-cloned with
//! `FSCTL_DUPLICATE_EXTENTS_TO_FILE`, instant and sharing space as APFS's `clonefile` does;
//! elsewhere (NTFS) it's copied in full. Either way the build output at the top is left out,
//! as on a Mac.

use std::fs::File;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use windows_sys::Win32::Foundation::HANDLE;

use super::is_build_output;
use crate::folder_links::make_junction;

/// Clones of at most this many bytes each; a call takes less than 4 GB.
const CLONE_CHUNK: u64 = 1 << 30;

/// Whether files on `source`'s volume can be block-cloned into `destination` (a folder that
/// exists): both on the same volume, one that counts its blocks' references.
pub(super) fn can_block_clone(source: &Path, destination: &Path) -> Result<bool> {
    let (source_volume, flags) = volume(source)?;
    let (destination_volume, _) = volume(destination)?;
    Ok(source_volume == destination_volume
        && flags & windows_sys::Win32::System::SystemServices::FILE_SUPPORTS_BLOCK_REFCOUNTING != 0)
}

/// The serial number and file system flags of the volume `path` is on.
fn volume(path: &Path) -> Result<(u32, u32)> {
    let folder = open_for_metadata(path)?;
    let (mut serial, mut flags) = (0u32, 0u32);
    // SAFETY: the handle is open for the call; the names aren't asked for.
    let succeeded = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW(
            folder.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            &mut flags,
            std::ptr::null_mut(),
            0,
        )
    };
    if succeeded == 0 {
        return Err(std::io::Error::last_os_error())
            .with_context(|| format!("reading the volume of {}", path.display()));
    }
    Ok((serial, flags))
}

/// A handle asking for no access, which a folder opens with too.
fn open_for_metadata(path: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

/// Copies the project at `source` to `destination`, which doesn't exist yet, block-cloning
/// each file where the volume can. Runs on a blocking thread.
pub(super) fn clone_folder(source: &Path, destination: &Path) -> Result<()> {
    let parent = destination
        .parent()
        .context("the pasture's folder has no parent")?;
    let mut clone = can_block_clone(source, parent).unwrap_or_else(|error| {
        log::warn!("{error:#}");
        false
    });
    if !clone {
        log::info!(
            "{} can't share blocks with {}; copying it in full",
            source.display(),
            parent.display()
        );
    }
    std::fs::create_dir(destination)
        .with_context(|| format!("creating {}", destination.display()))?;
    let mut folders = vec![(source.to_path_buf(), destination.to_path_buf(), true)];
    while let Some((from, to, top)) = folders.pop() {
        for entry in
            std::fs::read_dir(&from).with_context(|| format!("reading {}", from.display()))?
        {
            let entry = entry.with_context(|| format!("reading {}", from.display()))?;
            let file_type = entry.file_type()?;
            let name = entry.file_name();
            if top && is_build_output(&name, file_type) {
                continue;
            }
            let (from, to) = (entry.path(), to.join(&name));
            if file_type.is_symlink() {
                copy_link(&from, &to, source, destination)?;
            } else if file_type.is_dir() {
                std::fs::create_dir(&to).with_context(|| format!("creating {}", to.display()))?;
                folders.push((from, to, false));
            } else {
                if clone {
                    match clone_file(&from, &to) {
                        Ok(()) => continue,
                        Err(error) => {
                            log::warn!(
                                "block-cloning {} failed, copying the rest in full: {error:#}",
                                from.display()
                            );
                            clone = false;
                            std::fs::remove_file(&to).ok();
                        }
                    }
                }
                std::fs::copy(&from, &to).with_context(|| format!("copying {}", from.display()))?;
            }
        }
    }
    Ok(())
}

/// A link (a symbolic link or a junction) of the project at `source`, made again where it can
/// be in its copy at `destination`: Windows allows symbolic links only with Developer Mode or
/// as an administrator. Elsewhere a folder's becomes a junction, which needs neither, and a
/// file's is left out, as git for Windows leaves it a plain file.
fn copy_link(from: &Path, to: &Path, source: &Path, destination: &Path) -> Result<()> {
    let target = std::fs::read_link(from).with_context(|| format!("reading {}", from.display()))?;
    let mut target = dunce::simplified(&target).to_path_buf();
    let resolved = from
        .parent()
        .map_or(target.clone(), |parent| parent.join(&target));
    if target.is_absolute() {
        target = in_copy(&target, source, destination);
    }
    let made = if resolved.is_dir() {
        std::os::windows::fs::symlink_dir(&target, to)
    } else {
        std::os::windows::fs::symlink_file(&target, to)
    };
    if made.is_ok() {
        return Ok(());
    }
    if resolved.is_dir() {
        let resolved = std::path::absolute(&resolved)
            .with_context(|| format!("resolving {}", resolved.display()))?;
        make_junction(&in_copy(&resolved, source, destination), to)?;
    } else {
        log::warn!(
            "left out {}, a link this user can't make here",
            from.display()
        );
    }
    Ok(())
}

/// Where a link to the whole path `target` leads in the copy of `source` at `destination`: to
/// the copy's own, when that's in the project and copied with it.
fn in_copy(target: &Path, source: &Path, destination: &Path) -> PathBuf {
    let Ok(inside) = target.strip_prefix(source) else {
        return target.to_path_buf();
    };
    let is_left_out = inside.components().next().is_some_and(|top| {
        std::fs::symlink_metadata(source.join(top))
            .is_ok_and(|metadata| is_build_output(top.as_os_str(), metadata.file_type()))
    });
    if is_left_out {
        return target.to_path_buf();
    }
    destination.join(inside)
}

/// Block-clones `from` into a new file `to`: the same size, its blocks shared until either
/// changes (`FSCTL_DUPLICATE_EXTENTS_TO_FILE`), with its times and attributes.
fn clone_file(from: &Path, to: &Path) -> Result<()> {
    use windows_sys::Win32::System::Ioctl::{
        DUPLICATE_EXTENTS_DATA, FSCTL_DUPLICATE_EXTENTS_TO_FILE, FSCTL_GET_INTEGRITY_INFORMATION,
        FSCTL_GET_INTEGRITY_INFORMATION_BUFFER, FSCTL_SET_INTEGRITY_INFORMATION,
        FSCTL_SET_INTEGRITY_INFORMATION_BUFFER, FSCTL_SET_SPARSE,
    };

    let source = File::open(from).with_context(|| format!("opening {}", from.display()))?;
    let metadata = source.metadata()?;
    let destination = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(to)
        .with_context(|| format!("creating {}", to.display()))?;
    let source_handle = source.as_raw_handle();
    let destination_handle = destination.as_raw_handle();

    // Both files' integrity streams must match, and a sparse source needs a sparse copy.
    let mut integrity = FSCTL_GET_INTEGRITY_INFORMATION_BUFFER::default();
    control(
        source_handle,
        FSCTL_GET_INTEGRITY_INFORMATION,
        None::<&()>,
        Some(&mut integrity),
    )
    .context("reading the file's integrity")?;
    let wanted = FSCTL_SET_INTEGRITY_INFORMATION_BUFFER {
        ChecksumAlgorithm: integrity.ChecksumAlgorithm,
        Reserved: 0,
        Flags: integrity.Flags,
    };
    control(
        destination_handle,
        FSCTL_SET_INTEGRITY_INFORMATION,
        Some(&wanted),
        None::<&mut ()>,
    )
    .context("setting the copy's integrity")?;
    {
        use std::os::windows::fs::MetadataExt as _;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SPARSE_FILE
            != 0
        {
            control(
                destination_handle,
                FSCTL_SET_SPARSE,
                None::<&()>,
                None::<&mut ()>,
            )
            .context("making the copy sparse")?;
        }
    }
    let length = metadata.len();
    destination.set_len(length)?;
    // Whole clusters, the last one past the end included.
    let cluster = u64::from(integrity.ClusterSizeInBytes.max(4096));
    let rounded = length.div_ceil(cluster) * cluster;
    let mut offset = 0;
    while offset < rounded {
        let count = (rounded - offset).min(CLONE_CHUNK);
        let extents = DUPLICATE_EXTENTS_DATA {
            FileHandle: source_handle,
            SourceFileOffset: offset as i64,
            TargetFileOffset: offset as i64,
            ByteCount: count as i64,
        };
        control(
            destination_handle,
            FSCTL_DUPLICATE_EXTENTS_TO_FILE,
            Some(&extents),
            None::<&mut ()>,
        )
        .context("cloning the file's blocks")?;
        offset += count;
    }
    if let Ok(modified) = metadata.modified() {
        destination.set_modified(modified)?;
    }
    drop(destination);
    if metadata.permissions().readonly() {
        std::fs::set_permissions(to, metadata.permissions())?;
    }
    Ok(())
}

/// `DeviceIoControl` with an input and an output of the given types, or none.
fn control<In, Out>(
    handle: HANDLE,
    code: u32,
    input: Option<&In>,
    output: Option<&mut Out>,
) -> std::io::Result<()> {
    let (input, input_size) = match input {
        Some(input) => ((input as *const In).cast(), size_of::<In>() as u32),
        None => (std::ptr::null(), 0),
    };
    let (output, output_size) = match output {
        Some(output) => ((output as *mut Out).cast(), size_of::<Out>() as u32),
        None => (std::ptr::null_mut(), 0),
    };
    let mut returned = 0u32;
    // SAFETY: the buffers are the sizes given and outlive the call, which is synchronous.
    let succeeded = unsafe {
        windows_sys::Win32::System::IO::DeviceIoControl(
            handle,
            code,
            input,
            input_size,
            output,
            output_size,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if succeeded == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On NTFS (the test machine's temporary folder) a full copy, without the build output.
    #[test]
    fn copies_a_project_without_its_build_output() {
        let root = tempfile::tempdir().expect("a folder");
        let project = root.path().join("project");
        std::fs::create_dir_all(project.join("src/deep")).expect("folders");
        std::fs::create_dir_all(project.join("target/debug")).expect("build output");
        std::fs::write(project.join("src/deep/main.rs"), "fn main() {}").expect("a file");
        std::fs::write(project.join("target/debug/app.exe"), "built").expect("a file");
        std::fs::write(project.join("README"), "hi").expect("a file");
        let pasture = root.path().join("pasture");
        clone_folder(&project, &pasture).expect("copied");
        assert_eq!(
            std::fs::read_to_string(pasture.join("src/deep/main.rs")).expect("copied"),
            "fn main() {}"
        );
        assert_eq!(
            std::fs::read_to_string(pasture.join("README")).expect("copied"),
            "hi"
        );
        assert!(!pasture.join("target").exists());
    }

    /// A junction in the project, whose path is whole, leads to the copy's own folder in the
    /// copy, and one to a folder outside it or to build output, which isn't copied, stays.
    #[test]
    fn a_junction_in_the_copy_leads_into_the_copy() {
        let root = tempfile::tempdir().expect("a folder");
        let project = root.path().join("project");
        let elsewhere = root.path().join("elsewhere");
        for folder in [
            &project.join("skills/deploy"),
            &project.join("target"),
            &elsewhere,
        ] {
            std::fs::create_dir_all(folder).expect("folders");
        }
        make_junction(&project.join("skills/deploy"), &project.join("inside")).expect("linked");
        make_junction(&project.join("target"), &project.join("built")).expect("linked");
        make_junction(&elsewhere, &project.join("outside")).expect("linked");
        let pasture = root.path().join("pasture");
        clone_folder(&project, &pasture).expect("copied");
        let leads_to =
            |link: &str, target: &Path| crate::folder_links::leads_to(&pasture.join(link), target);
        assert!(leads_to("inside", &pasture.join("skills/deploy")));
        assert!(leads_to("built", &project.join("target")));
        assert!(leads_to("outside", &elsewhere));
    }

    /// With `AGENTZ_TEST_REFS` naming a folder on ReFS (a Dev Drive), files there are
    /// block-cloned.
    #[test]
    fn block_clones_on_refs() {
        let Some(refs) = std::env::var_os("AGENTZ_TEST_REFS") else {
            return;
        };
        let root = tempfile::tempdir_in(refs).expect("a folder");
        assert!(can_block_clone(root.path(), root.path()).expect("its volume"));
        let source = root.path().join("big");
        let contents: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&source, &contents).expect("a file");
        let copy = root.path().join("copy");
        clone_file(&source, &copy).expect("cloned");
        assert_eq!(std::fs::read(&copy).expect("the copy"), contents);

        // A project, as a pasture clones it.
        let project = root.path().join("project");
        std::fs::create_dir_all(project.join("src")).expect("folders");
        std::fs::create_dir_all(project.join("target")).expect("build output");
        std::fs::write(project.join("src/data"), &contents).expect("a file");
        std::fs::write(project.join("target/app.exe"), "built").expect("a file");
        let pasture = root.path().join("pasture");
        clone_folder(&project, &pasture).expect("cloned");
        assert_eq!(
            std::fs::read(pasture.join("src/data")).expect("cloned"),
            contents
        );
        assert!(!pasture.join("target").exists());
    }
}
