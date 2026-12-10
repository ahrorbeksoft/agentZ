//! Embeds `resources/Info.plist` in the macOS server's `__TEXT,__info_plist` section.
//!
//! Started by the login item, `agentz-server` is the responsible process for every agent and
//! terminal command it runs, so macOS asks it, not the app, for Local Network access. Without
//! an `NSLocalNetworkUsageDescription` of its own, macOS can't ask and refuses every connection
//! to this network (EHOSTUNREACH) without a prompt. codesign binds the embedded plist when it
//! signs the server (`tooling/bundle-mac.sh`), and the grant is kept for its identifier.

use std::{env, error::Error, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=resources/Info.plist");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return Ok(());
    }
    let template = fs::read_to_string("resources/Info.plist")?;
    let plist = PathBuf::from(env::var("OUT_DIR")?).join("Info.plist");
    fs::write(
        &plist,
        template.replace("@VERSION@", &env::var("CARGO_PKG_VERSION")?),
    )?;
    println!(
        "cargo:rustc-link-arg-bin=agentz-server=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        plist.display()
    );
    Ok(())
}
