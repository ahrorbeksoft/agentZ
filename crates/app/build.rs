#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

//! Builds the dictation helper, `agentz-dictation`, beside the app's executable on macOS.
//!
//! The helper is Swift (`native/dictation`, from t3code's Apple Speech helper): it records the
//! microphone, with its permission and device choice, which need AVFoundation; recognition is
//! the app's own (`speech`). It's compiled with `swiftc`, which the Command Line Tools
//! have, into the profile's folder (`target/debug`), where the app looks for it and
//! `tooling/bundle-mac.sh` takes it from, with `Info.plist` embedded for its microphone grant.
//! Without Swift or a macOS SDK the app is built without it and offers no dictation, as
//! t3code's development builds do.

use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const SOURCES: [&str; 4] = [
    "native/dictation/Dictation.swift",
    "native/dictation/Languages.swift",
    "native/dictation/Listen.swift",
    "native/dictation/Microphone.swift",
];
const PLIST: &str = "native/dictation/Info.plist";

fn main() -> Result<(), Box<dyn Error>> {
    for source in SOURCES.iter().chain([&PLIST]) {
        println!("cargo:rerun-if-changed={source}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return Ok(());
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    // OUT_DIR is `<profile>/build/app-<hash>/out`, or `<profile>/build/app/<hash>/out` in
    // newer cargo; the executables are in `<profile>`.
    let Some(profile_dir) = out_dir
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
    else {
        return Err("no profile folder above OUT_DIR".into());
    };
    let plist = out_dir.join("Info.plist");
    fs::write(
        &plist,
        fs::read_to_string(PLIST)?.replace("@VERSION@", &env::var("CARGO_PKG_VERSION")?),
    )?;
    let arch = match env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64",
        other => other,
    }
    .to_string();
    let helper = profile_dir.join("agentz-dictation");
    if let Err(error) = compile(&arch, &plist, &out_dir, &helper) {
        println!(
            "cargo:warning=Skipping the dictation helper (needs Swift and a macOS SDK): {error}"
        );
        // An older helper would outlive the sources it no longer matches.
        if helper.exists() {
            fs::remove_file(&helper)?;
        }
    } else {
        // Built again if it's deleted.
        println!("cargo:rerun-if-changed={}", helper.display());
    }
    Ok(())
}

fn compile(arch: &str, plist: &Path, out_dir: &Path, helper: &Path) -> Result<(), Box<dyn Error>> {
    // Built aside and moved into place, so a running app never sees half a helper.
    let built = out_dir.join("agentz-dictation");
    let status = Command::new("xcrun")
        .args(["swiftc", "-O", "-swift-version", "5", "-parse-as-library"])
        // The oldest macOS whose APIs it uses (`Locale.language`), so it runs wherever the
        // app does from there, built on any recent SDK.
        .args(["-target", &format!("{arch}-apple-macos13.0")])
        .args(SOURCES)
        .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT"])
        .args(["-Xlinker", "__info_plist", "-Xlinker"])
        .arg(plist)
        .arg("-o")
        .arg(&built)
        .status()?;
    if !status.success() {
        return Err(format!("swiftc exited with {status}").into());
    }
    // Cargo runs this script again for a watched file newer than the script's own start, which
    // a helper just built always is: every build then compiled it and the app once more.
    fs::File::options()
        .write(true)
        .open(&built)?
        .set_modified(fs::metadata(PLIST)?.modified()?)?;
    fs::rename(&built, helper)?;
    Ok(())
}
