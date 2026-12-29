//! A folder's link to another folder, as agentZ gives agents its skills and a project's: a
//! symbolic link, or on Windows, which allows those only with Developer Mode or as an
//! administrator, a junction, which any user can make.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

/// Makes `link` lead to the folder `target`, absolute or relative to the link's own folder.
pub(crate) fn make(target: &Path, link: &Path) -> Result<()> {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).map_err(anyhow::Error::from);
    #[cfg(windows)]
    let made = {
        // Windows doesn't follow a relative link written with `/`.
        let target: PathBuf = target.components().collect();
        std::os::windows::fs::symlink_dir(&target, link)
            .map_err(anyhow::Error::from)
            .or_else(|_| make_junction(&resolved(link, &target)?, link))
    };
    made.with_context(|| format!("linking {} to {}", link.display(), target.display()))
}

/// Whether `link` is a link that leads where [`make`] made one to `target` lead.
pub(crate) fn leads_to(link: &Path, target: &Path) -> bool {
    let Ok(to) = std::fs::read_link(link) else {
        return false;
    };
    // A junction names its folder whole, even one made for a relative target.
    to == target
        || (cfg!(windows)
            && resolved(link, &to)
                .is_ok_and(|to| resolved(link, target).is_ok_and(|target| to == target)))
}

/// Removes `link`, never what it leads to.
pub(crate) fn remove(link: &Path) -> Result<()> {
    #[cfg(windows)]
    let is_folder_link = {
        use std::os::windows::fs::FileTypeExt as _;
        std::fs::symlink_metadata(link).is_ok_and(|metadata| metadata.file_type().is_symlink_dir())
    };
    #[cfg(not(windows))]
    let is_folder_link = false;
    // Windows removes a folder's link as a folder.
    if is_folder_link {
        std::fs::remove_dir(link)
    } else {
        std::fs::remove_file(link)
    }
    .with_context(|| format!("removing {}", link.display()))
}

/// Where a link at `link` to `target` leads, whole: by its text alone, since what it leads to
/// may not be there.
fn resolved(link: &Path, target: &Path) -> Result<PathBuf> {
    let folder = link.parent().context("the link is in no folder")?;
    let target = folder.join(target);
    std::path::absolute(dunce::simplified(&target))
        .with_context(|| format!("resolving {}", target.display()))
}

/// `mklink /J`, a folder's link any user can make. `target` is absolute, as a junction's is.
#[cfg(windows)]
#[allow(
    clippy::disallowed_methods,
    reason = "a moment's work, and only where symbolic links aren't allowed"
)]
pub(crate) fn make_junction(target: &Path, link: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt as _;

    /// A console the command can use, with no window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // `cmd` takes a `/` for a switch, and a bare `&` for the next command.
    let quoted = |path: &Path| {
        let mut quoted = std::ffi::OsString::from("\"");
        quoted.push(path.components().collect::<PathBuf>());
        quoted.push("\"");
        quoted
    };
    let status = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .raw_arg(quoted(link))
        .raw_arg(quoted(target))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .context("running mklink")?;
    anyhow::ensure!(
        status.success(),
        "linking {} to {} failed",
        link.display(),
        target.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A relative link and a whole one are told from links elsewhere, and removing one leaves
    /// the folder it leads to.
    #[test]
    fn a_folders_link_is_known_by_where_it_leads() {
        let root = tempfile::tempdir().expect("temp dir");
        let folder = root.path().join("skills/deploy");
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("SKILL.md"), "Ship it.").expect("a file");
        std::fs::create_dir_all(root.path().join("agent/skills")).expect("a folder");
        let link = root.path().join("agent/skills/deploy");
        for target in [Path::new("../../skills/deploy"), folder.as_path()] {
            make(target, &link).expect("linked");
            assert_eq!(
                std::fs::read_to_string(link.join("SKILL.md")).expect("read through the link"),
                "Ship it."
            );
            assert!(leads_to(&link, target));
            assert!(!leads_to(&link, Path::new("../../skills/other")));
            remove(&link).expect("removed");
            assert!(std::fs::symlink_metadata(&link).is_err());
            assert!(folder.join("SKILL.md").is_file());
        }
        assert!(!leads_to(&folder, &folder), "a folder is no link");
    }

    /// Where symbolic links aren't allowed, a junction stands for the relative link.
    #[cfg(windows)]
    #[test]
    fn a_junction_leads_where_the_relative_link_would() {
        let root = tempfile::tempdir().expect("temp dir");
        let folder = root.path().join("skills & more/deploy");
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::create_dir_all(root.path().join("agent")).expect("a folder");
        let link = root.path().join("agent/deploy");
        make_junction(&folder, &link).expect("linked");
        assert!(leads_to(&link, Path::new("../skills & more/deploy")));
        assert!(!leads_to(&link, Path::new("../skills & more/other")));
        remove(&link).expect("removed");
        assert!(folder.is_dir());
    }
}
